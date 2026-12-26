use glam::{Mat4, Vec3};

use super::chunk_pass::build_cloud_pipeline;
use super::pipelines::{
    build_pipeline, build_post_pipeline, build_shadow_color_pipeline, build_shadow_pipeline,
    build_sky_pipeline,
};
use super::types::{
    BloomUniform, EntityVertex, GtaoUniform, HudVertex, UiOverlayData, VolumetricUniform,
};
use super::{GpuRenderer, HDR_FORMAT};

pub(super) fn hash_shader_sources(
    world_wgsl: &str,
    post_wgsl: &str,
    extra_passes: &[(String, std::borrow::Cow<'_, str>)],
) -> u64 {
    // Align content hashing with `rc_shader_compat::TranslationCache::compute_hash`.
    let world_hex = rc_shader_compat::TranslationCache::compute_hash(world_wgsl.as_bytes());
    let post_hex = rc_shader_compat::TranslationCache::compute_hash(post_wgsl.as_bytes());
    let mut combined = format!("{world_hex}:{post_hex}");
    for (name, wgsl) in extra_passes {
        let pass_hex = rc_shader_compat::TranslationCache::compute_hash(wgsl.as_bytes());
        combined.push(':');
        combined.push_str(name);
        combined.push('=');
        combined.push_str(&pass_hex);
    }
    let combined_hex = rc_shader_compat::TranslationCache::compute_hash(combined.as_bytes());
    u64::from_str_radix(&combined_hex, 16).unwrap_or(0)
}

impl GpuRenderer {
    /// Request a lossless PNG screenshot capture on the next rendered frame (`F2`).
    pub fn request_screenshot(&mut self, dir: std::path::PathBuf) {
        self.pending_screenshot_dir = Some(dir);
    }

    /// Take the outcome of the most recent screenshot capture, if any.
    /// N47 (v216): Non-blocking poll for in-flight GPU staging readbacks & background PNG encoders.
    pub fn poll_screenshots(&mut self) {
        if !self.in_flight_screenshots.is_empty() {
            self.gpu.device.poll(wgpu::Maintain::Poll);
            let mut remaining = Vec::with_capacity(self.in_flight_screenshots.len());
            for job in self.in_flight_screenshots.drain(..) {
                if let Err(still_pending) = job.try_dispatch_background(&self.screenshot_done_tx) {
                    remaining.push(still_pending);
                }
            }
            self.in_flight_screenshots = remaining;
        }
        if self.last_screenshot_result.is_none() {
            if let Ok(res) = self.screenshot_done_rx.try_recv() {
                self.last_screenshot_result = Some(res.map(|p| p.to_string_lossy().into_owned()));
            }
        }
    }

    pub fn take_screenshot_result(&mut self) -> Option<Result<String, String>> {
        self.poll_screenshots();
        self.last_screenshot_result.take()
    }

    /// N49 (v218): Reconfigure swapchain surface in-place after `SurfaceError::Lost | Outdated`.
    pub fn apply_shader_pack(
        &mut self,
        shader_pack: &dyn rc_shaders::ShaderPack,
        option_values: &rc_data::shader_pack_meta::ShaderOptionValues,
    ) -> Result<(), String> {
        let Some(world) = self.world.as_mut() else {
            return Ok(());
        };
        let graph_limits = rc_shader_compat::HardwareLimits {
            max_color_attachments: self.gpu.device.limits().max_color_attachments,
            ..rc_shader_compat::HardwareLimits::default()
        };
        let mut graph_nodes = rc_shader_compat::default_rustcraft_pass_graph();
        let meta = shader_pack.meta();
        if let Some(custom_post) = meta.post_shader_file.as_deref() {
            if !custom_post.trim().is_empty() {
                let insert_idx = graph_nodes
                    .iter()
                    .position(|n| n.stage == rc_shader_compat::PassStageKind::Final)
                    .unwrap_or(graph_nodes.len());
                graph_nodes.insert(
                    insert_idx,
                    rc_shader_compat::PassNode {
                        name: format!("pack_post:{}", meta.id),
                        stage: rc_shader_compat::PassStageKind::Composite,
                        reads: vec!["hdr_color".to_owned(), "depthtex0".to_owned()],
                        writes: vec!["hdr_color".to_owned()],
                        uses_ping_pong: true,
                        color_targets: 1,
                    },
                );
            }
        }
        let pass_graph = match rc_shader_compat::validate_pass_graph(&graph_nodes, graph_limits) {
            Ok(g) => g,
            Err(e) => {
                let msg = format!("render pass graph validation failed: {e}");
                self.gpu.record_shader_fallback(shader_pack.id(), &msg);
                return Err(msg);
            }
        };
        if let Err(mismatches) = rc_shader_compat::validate_bridge_binding_layout(
            rc_shader_compat::RUSTCRAFT_STANDARD_BINDING_SLOTS,
        ) {
            let msg = format!("bridge binding layout mismatch: {}", mismatches.join("; "));
            self.gpu.record_shader_fallback(shader_pack.id(), &msg);
            return Err(msg);
        }
        for w in &pass_graph.warnings {
            log::warn!(
                "[shaders] pass graph warning for '{}': {w}",
                shader_pack.id()
            );
        }
        let world_wgsl = shader_pack.world_wgsl_with_options(option_values);
        let post_wgsl = shader_pack.post_wgsl_with_options(option_values);
        let extra_passes = shader_pack.extra_post_passes(option_values);
        let src_hash = hash_shader_sources(&world_wgsl, &post_wgsl, &extra_passes);
        if src_hash == world.shader_source_hash {
            self.gpu.clear_shader_error();
            return Ok(());
        }
        let scope_label = format!("shader-pack:{}", shader_pack.id());
        let surface_format = self.gpu.config.format;
        let world_shader = match self
            .gpu
            .create_shader_module_checked("rustcraft-world-shader-reloaded", world_wgsl)
        {
            Ok(m) => m,
            Err(err) => {
                self.gpu.record_shader_fallback(shader_pack.id(), &err);
                return Err(err);
            }
        };
        let post_shader = match self
            .gpu
            .create_shader_module_checked("rustcraft-post-shader-reloaded", post_wgsl)
        {
            Ok(m) => m,
            Err(err) => {
                self.gpu.record_shader_fallback(shader_pack.id(), &err);
                return Err(err);
            }
        };
        let built = self.gpu.run_in_error_scope(&scope_label, |device| {
            let shadow_near_pipeline = build_shadow_pipeline(
                device,
                &world.shadow_layout,
                &world_shader,
                "shadow_near_vs",
                "rustcraft-shadow-near-pipeline",
            );
            let shadow_far_pipeline = build_shadow_pipeline(
                device,
                &world.shadow_layout,
                &world_shader,
                "shadow_far_vs",
                "rustcraft-shadow-far-pipeline",
            );
            let shadow_color_pipeline =
                build_shadow_color_pipeline(device, &world.shadow_layout, &world_shader);
            let sky_pipeline =
                build_sky_pipeline(device, &world.main_layout, &world_shader, HDR_FORMAT);
            let cloud_pipeline =
                build_cloud_pipeline(device, &world.main_layout, &world_shader, HDR_FORMAT);
            let opaque_pipeline = build_pipeline(
                device,
                &world.main_layout,
                &world_shader,
                HDR_FORMAT,
                "rustcraft-opaque-pipeline",
                wgpu::BlendState::REPLACE,
                true,
                Some(wgpu::Face::Back),
            );
            let water_pipeline = build_pipeline(
                device,
                &world.main_layout,
                &world_shader,
                HDR_FORMAT,
                "rustcraft-water-pipeline",
                wgpu::BlendState::ALPHA_BLENDING,
                false,
                None,
            );
            let post_pipeline =
                build_post_pipeline(device, &world.post_layout, &post_shader, surface_format);
            let mut custom_post_passes = Vec::with_capacity(extra_passes.len());
            for (pass_name, pass_wgsl) in extra_passes {
                let pass_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(&pass_name),
                    source: wgpu::ShaderSource::Wgsl(pass_wgsl),
                });
                let pipe = build_post_pipeline(device, &world.post_layout, &pass_mod, HDR_FORMAT);
                custom_post_passes.push((pass_name, pipe));
            }
            (
                shadow_near_pipeline,
                shadow_far_pipeline,
                shadow_color_pipeline,
                sky_pipeline,
                cloud_pipeline,
                opaque_pipeline,
                water_pipeline,
                post_pipeline,
                custom_post_passes,
            )
        });
        let (
            shadow_near_pipeline,
            shadow_far_pipeline,
            shadow_color_pipeline,
            sky_pipeline,
            cloud_pipeline,
            opaque_pipeline,
            water_pipeline,
            post_pipeline,
            custom_post_passes,
        ) = match built {
            Ok(pipes) => pipes,
            Err(err) => {
                self.gpu.record_shader_fallback(shader_pack.id(), &err);
                return Err(err);
            }
        };
        self.gpu.clear_shader_error();
        world.shadow_near_pipeline = shadow_near_pipeline;
        world.shadow_far_pipeline = shadow_far_pipeline;
        world.shadow_color_pipeline = shadow_color_pipeline;
        world.sky_pipeline = sky_pipeline;
        world.cloud_pipeline = cloud_pipeline;
        world.opaque_pipeline = opaque_pipeline;
        world.water_pipeline = water_pipeline;
        world.post_pipeline = post_pipeline;
        world.custom_post_passes = custom_post_passes;
        world.active_pass_graph = Some(pass_graph);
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
        let verts = rc_ui::hud::build_loading_geometry(
            self.aspect(),
            progress,
            stage,
            detail,
            elapsed_secs,
            1.0,
        );
        let splash_count = self
            .scratch
            .fade_vb
            .upload(&self.gpu.device, &self.gpu.queue, &verts);

        let output = self.gpu.surface.get_current_texture()?;
        let color_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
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
            self.flush_glyph_atlas_uploads();
            pass.set_pipeline(&self.hud_pipeline);
            pass.set_bind_group(0, &self.glyph_bind_group, &[]);
            if let Some(vb) = self.scratch.fade_vb.slice_for::<HudVertex>(splash_count) {
                pass.set_vertex_buffer(0, vb);
                pass.draw(0..splash_count, 0..1);
            }
        }
        let screenshot_job = if let Some(dir) = self.pending_screenshot_dir.take() {
            if self.gpu.surface_supports_copy_src
                && self.gpu.config.width > 0
                && self.gpu.config.height > 0
            {
                let padded = crate::screenshot::padded_row_bytes(self.gpu.config.width);
                let buf_size = (padded as u64) * (self.gpu.config.height as u64);
                let staging = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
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
                            rows_per_image: Some(self.gpu.config.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: self.gpu.config.width,
                        height: self.gpu.config.height,
                        depth_or_array_layers: 1,
                    },
                );
                Some((staging, dir))
            } else {
                self.last_screenshot_result =
                    Some(Err("GPU swapchain does not support COPY_SRC".to_owned()));
                None
            }
        } else {
            None
        };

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
        output.present();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_post_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        cam: Vec3,
        sun_dir: Vec3,
        elapsed_secs: f32,
        is_temporal: bool,
        inv_view_proj: Mat4,
        light_view_proj: Mat4,
        light_view_proj_far: Mat4,
        entity_count: u32,
        entity_translucent_count: u32,
        overlay: &UiOverlayData<'_>,
    ) -> (usize, bool) {
        let Some(world) = self.world.as_ref() else {
            return (self.history_idx, false);
        };
        // Pass 1.6: W74 Half-Resolution Ground-Truth Ambient Occlusion (GTAO) + Depth-Aware Bilateral Blur
        // Runs strictly in Shader Pack mode (`uses_post`); zero GPU cost in Pure Vanilla mode.
        if overlay.shader_params.post_params[0] > 0.5 && overlay.shader_params.gtao_enabled {
            let gtao_u = GtaoUniform {
                inv_view_proj: inv_view_proj.to_cols_array_2d(),
                camera_pos: [cam.x, cam.y, cam.z, (self.frame_index % 64) as f32],
                params: [
                    self.gpu.render_width.max(1) as f32,
                    self.gpu.render_height.max(1) as f32,
                    (self.gpu.render_width / 2).max(1) as f32,
                    (self.gpu.render_height / 2).max(1) as f32,
                ],
            };
            self.gpu
                .queue
                .write_buffer(&world.gtao_uniform_buf, 0, bytemuck::bytes_of(&gtao_u));
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-gtao-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.gtao_raw_view,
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
                pass.set_pipeline(&world.gtao_pipeline);
                pass.set_bind_group(0, &world.gtao_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-gtao-blur-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.gtao_blur_view,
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
                pass.set_pipeline(&world.gtao_blur_pipeline);
                pass.set_bind_group(0, &world.gtao_blur_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        } else if overlay.shader_params.post_params[0] > 0.5 {
            // P1-F2-02: Clear stale GTAO blur buffer to 1.0 (unoccluded) when toggled off at runtime.
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-gtao-clear-disabled"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.gtao_blur_view,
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
        }

        let write_hist_idx = 1 - self.history_idx;
        let post_on = overlay.shader_params.post_params[0] > 0.5;

        // Pass 1.65: W77 5-Level HDR Bloom Pyramid + W78 Auto-Exposure + W77 Volumetric God-Rays (Shader Mode only)
        if post_on {
            // 1.65a: 5-Level Jimenez 13-Tap Downsample (`1/2 -> 1/4 -> 1/8 -> 1/16 -> 1/32`)
            for lvl in 0..5 {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-bloom-down-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.bloom_views[lvl],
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
                pass.set_pipeline(&world.bloom_down_pipeline);
                pass.set_bind_group(0, &world.bloom_down_bgs[lvl], &[]);
                pass.draw(0..3, 0..1);
            }

            // 1.65b: W78 1x1 Human-Eye Auto-Exposure Adaptation from 1/32 Bloom mip (`bloom_views[4].a`)
            let frame_dt = if self.last_elapsed_secs > 0.0 && elapsed_secs > self.last_elapsed_secs
            {
                (elapsed_secs - self.last_elapsed_secs).clamp(0.001, 0.25)
            } else {
                0.016
            };
            let exp_u = BloomUniform {
                params: [
                    0.0,
                    0.0,
                    frame_dt,
                    if self.fx_history_valid { 1.0 } else { 0.0 },
                ],
            };
            self.gpu
                .queue
                .write_buffer(&world.exposure_uniform_buf, 0, bytemuck::bytes_of(&exp_u));
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-exposure-adapt-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.exposure_views[write_hist_idx],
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
                pass.set_pipeline(&world.exposure_pipeline);
                pass.set_bind_group(0, &world.exposure_bgs[self.history_idx], &[]);
                pass.draw(0..3, 0..1);
            }

            // 1.65c: 4-Step Additive 9-Tap Tent Filter Upsample (`1/32 -> 1/16 -> 1/8 -> 1/4 -> 1/2`)
            for lvl in (0..4).rev() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-bloom-up-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.bloom_views[lvl],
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
                pass.set_pipeline(&world.bloom_up_pipeline);
                pass.set_bind_group(0, &world.bloom_up_bgs[lvl], &[]);
                pass.draw(0..3, 0..1);
            }

            // 1.65d: W77 Half-Resolution 16-Step Shadow-Map Raymarched Volumetric Crepuscular God-Rays
            if overlay.shader_params.godrays_enabled {
                let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
                    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let day_val = smoothstep(-0.20, 0.24, sun_dir.y);
                let sunset_val = smoothstep(0.38, -0.02, (sun_dir.y - 0.03).abs())
                    * smoothstep(-0.22, 0.0, sun_dir.y);
                let vol_u = VolumetricUniform {
                    inv_view_proj: inv_view_proj.to_cols_array_2d(),
                    light_view_proj: light_view_proj.to_cols_array_2d(),
                    light_view_proj_far: light_view_proj_far.to_cols_array_2d(),
                    camera_pos: [cam.x, cam.y, cam.z, (self.frame_index % 64) as f32],
                    sun_dir_rain: [sun_dir.x, sun_dir.y, sun_dir.z, overlay.rain_strength],
                    params: [
                        day_val,
                        sunset_val,
                        overlay.dimension_id as f32,
                        if self.fx_history_valid { 1.0 } else { 0.0 },
                    ],
                };
                self.gpu.queue.write_buffer(
                    &world.volumetric_uniform_buf,
                    0,
                    bytemuck::bytes_of(&vol_u),
                );
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rustcraft-volumetric-godray-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &world.godray_views[write_hist_idx],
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
                    pass.set_pipeline(&world.volumetric_pipeline);
                    pass.set_bind_group(0, &world.volumetric_bgs[self.history_idx], &[]);
                    pass.draw(0..3, 0..1);
                }
            } else {
                // P1-F2-02: Clear stale god-ray buffer to transparent black when toggled off at runtime.
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-godray-clear-disabled"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.godray_views[write_hist_idx],
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                });
            }
        }

        // Pass 1.7: W78 Anti-Ghosting Dynamic Entity/Particle Mask + Pass 1.75 TAA/TSR Resolve
        if is_temporal {
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-dynamic-mask-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.dynamic_mask_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
                pass.set_pipeline(&world.dynamic_mask_pipeline);
                if let Some(eslice) = self
                    .scratch
                    .entity_vb
                    .slice_for::<EntityVertex>(entity_count)
                {
                    pass.set_vertex_buffer(0, eslice);
                    pass.draw(0..entity_count, 0..1);
                }
                if let Some(tslice) = self
                    .scratch
                    .entity_translucent_vb
                    .slice_for::<EntityVertex>(entity_translucent_count)
                {
                    pass.set_vertex_buffer(0, tslice);
                    pass.draw(0..entity_translucent_count, 0..1);
                }
            }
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

        // Pass 1.75: Dynamic external shader pack composite passes on dedicated ping-pong HDR
        // targets (`custom_post_views[0..2]`), completely isolated from TAA `history_views`.
        let mut custom_post_result_idx: Option<usize> = None;
        if !world.custom_post_passes.is_empty() {
            for (pass_idx, (pass_name, pass_pipe)) in world.custom_post_passes.iter().enumerate() {
                let target_idx = pass_idx & 1;
                let mut cpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(pass_name),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.custom_post_views[target_idx],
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
                cpass.set_pipeline(pass_pipe);
                if let Some(prev_custom) = custom_post_result_idx {
                    cpass.set_bind_group(0, &world.custom_post_bind_groups[prev_custom], &[]);
                } else if is_temporal {
                    cpass.set_bind_group(0, &world.post_history_bind_groups[write_hist_idx], &[]);
                } else {
                    cpass.set_bind_group(0, &world.post_bind_groups[write_hist_idx], &[]);
                }
                cpass.draw(0..3, 0..1);
                custom_post_result_idx = Some(target_idx);
            }
        }

        // Pass 1.8: FSR 1.0 EASU+RCAS / TSR RCAS + GTAO + Auto-Exposure + 5-Level Bloom + Volumetric God-Rays -> Swapchain
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-post-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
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
            if let Some(custom_idx) = custom_post_result_idx {
                pass.set_bind_group(0, &world.custom_post_bind_groups[custom_idx], &[]);
            } else if is_temporal {
                pass.set_bind_group(0, &world.post_history_bind_groups[write_hist_idx], &[]);
            } else {
                pass.set_bind_group(0, &world.post_bind_groups[write_hist_idx], &[]);
            }
            pass.draw(0..3, 0..1);
        }

        (write_hist_idx, post_on)
    }

    pub(super) fn encode_screenshot_copy(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::SurfaceTexture,
    ) -> Option<(wgpu::Buffer, std::path::PathBuf)> {
        // N47 (v216): Asynchronous F2 screenshot staging copy (<0.5ms on main thread)

        if let Some(dir) = self.pending_screenshot_dir.take() {
            if self.gpu.surface_supports_copy_src
                && self.gpu.config.width > 0
                && self.gpu.config.height > 0
            {
                let padded = crate::screenshot::padded_row_bytes(self.gpu.config.width);
                let buf_size = (padded as u64) * (self.gpu.config.height as u64);
                let staging = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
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
                            rows_per_image: Some(self.gpu.config.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: self.gpu.config.width,
                        height: self.gpu.config.height,
                        depth_or_array_layers: 1,
                    },
                );
                Some((staging, dir))
            } else {
                self.last_screenshot_result =
                    Some(Err("GPU swapchain does not support COPY_SRC".to_owned()));
                None
            }
        } else {
            None
        }
    }
}
