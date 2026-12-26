use std::sync::Arc;

use winit::window::Window;

use super::GpuRenderer;
use super::pipelines::{
    create_bloom_bind_group, create_bloom_mip_view, create_depth_texture_and_view,
    create_depth_view, create_dynamic_mask_view, create_exposure_bind_group,
    create_gtao_bind_group, create_gtao_blur_bind_group, create_gtao_view,
    create_hdr_texture_and_view, create_hdr_view, create_post_bind_group, create_taa_bind_group,
    create_volumetric_bind_group,
};
use super::types::BloomUniform;

/// N46 (v215): Safe swapchain present-mode negotiation strictly against `caps.present_modes`:
/// - VSync ON: `Fifo` (guaranteed by Vulkan/DX12/Metal), falling back to first supported mode.
/// - VSync OFF: prefer `Mailbox` (tear-free high refresh), then `Immediate`, then `FifoRelaxed`/`Fifo`.
pub(super) fn select_present_mode(
    present_modes: &[wgpu::PresentMode],
    vsync: bool,
) -> wgpu::PresentMode {
    if vsync {
        if present_modes.contains(&wgpu::PresentMode::FifoRelaxed) {
            wgpu::PresentMode::FifoRelaxed
        } else if present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        }
    } else if present_modes.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else if present_modes.contains(&wgpu::PresentMode::Immediate) {
        wgpu::PresentMode::Immediate
    } else if present_modes.contains(&wgpu::PresentMode::FifoRelaxed) {
        wgpu::PresentMode::FifoRelaxed
    } else if present_modes.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        present_modes
            .first()
            .copied()
            .unwrap_or(wgpu::PresentMode::Fifo)
    }
}

/// Owns the wgpu device, queue, swapchain surface configuration, and render-target depth attachments.
pub(super) struct GpuContext {
    pub(super) surface: wgpu::Surface<'static>,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) present_modes: Vec<wgpu::PresentMode>,
    pub(super) upscaler: rc_device::upscaler::UpscalerMode,
    pub(super) render_width: u32,
    pub(super) render_height: u32,
    pub(super) depth_tex: wgpu::Texture,
    pub(super) depth_view: wgpu::TextureView,
    pub(super) hand_depth_view: wgpu::TextureView,
    pub(super) paperdoll_depth_view: wgpu::TextureView,
    pub(super) supports_multi_draw_indirect: bool,
    pub(super) surface_supports_copy_src: bool,
    pub(super) minimized: bool,
    pub(super) last_shader_error: Option<String>,
}

impl GpuContext {
    /// Fallible GPU context initialization returning `Err(String)` instead of panicking.
    ///
    /// Preferred entry point for graceful error reporting/recovery.
    pub(super) fn try_new(
        window: Arc<Window>,
        backend_override: Option<&str>,
    ) -> Result<(Self, String, String), String> {
        let size = window.inner_size();
        let candidates = preferred_gpu_backends(backend_override);
        let mut chosen: Option<(wgpu::Surface<'static>, wgpu::Adapter)> = None;

        for (label, backends) in candidates {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            });
            let Ok(surface) = instance.create_surface(window.clone()) else {
                continue;
            };
            if let Some(adapter) =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                }))
            {
                log::info!("[gpu]   selected native backend: {label}");
                chosen = Some((surface, adapter));
                break;
            }
        }

        let (surface, adapter) = match chosen {
            Some(pair) => pair,
            None => {
                let allow_sw = std::env::var("RUSTCRAFT_ALLOW_SOFTWARE_GPU")
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                if !allow_sw {
                    let msg = "未检测到可用的硬件 GPU 适配器（已禁止静默回退到软件 CPU 渲染；请检查显卡驱动或设置 RUSTCRAFT_ALLOW_SOFTWARE_GPU=1 强制启用）".to_owned();
                    rc_platform::platform::log_blackbox("ERROR", &msg);
                    return Err(msg);
                }
                log::warn!(
                    "[gpu]   no hardware GPU available; explicitly falling back to software adapter (RUSTCRAFT_ALLOW_SOFTWARE_GPU=1)"
                );
                let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
                let surface = instance.create_surface(window).map_err(|e| {
                    let msg = format!("failed to create wgpu surface: {e}");
                    rc_platform::platform::log_blackbox("ERROR", &msg);
                    msg
                })?;
                let adapter =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: true,
                    }))
                    .ok_or_else(|| {
                        let msg = "no compatible GPU adapter found".to_owned();
                        rc_platform::platform::log_blackbox("ERROR", &msg);
                        msg
                    })?;
                (surface, adapter)
            }
        };

        let info = adapter.get_info();
        let backend_name = format!("{:?}", info.backend);
        let adapter_name = info.name;
        rc_platform::platform::set_blackbox_gpu_info(format!("{adapter_name} ({backend_name})"));
        rc_platform::platform::log_blackbox(
            "INFO",
            &format!("GPU initialized: {adapter_name} ({backend_name})"),
        );
        let supports_multi_draw_indirect = adapter
            .features()
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT);
        log::info!(
            "[gpu]   multi_draw_indirect: {}",
            if supports_multi_draw_indirect {
                "enabled (hardware batch)"
            } else {
                "fallback (indexed loop)"
            }
        );

        let required_features = if supports_multi_draw_indirect {
            wgpu::Features::MULTI_DRAW_INDIRECT
        } else {
            wgpu::Features::empty()
        };

        let adapter_limits = adapter.limits();
        let mut required_limits =
            wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits.clone());
        // P1-F4-01: Request available sampled-texture headroom (up to 32) above the 16-slot
        // downlevel floor so shader packs never collide with `main_bgl`'s 16-texture baseline.
        required_limits.max_sampled_textures_per_shader_stage = adapter_limits
            .max_sampled_textures_per_shader_stage
            .clamp(16, 32);

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rustcraft-device"),
                required_features,
                required_limits,
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| {
            let msg = format!("failed to create wgpu device: {e}");
            rc_platform::platform::log_blackbox("ERROR", &msg);
            msg
        })?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| {
                let msg = "surface reports no supported texture formats".to_owned();
                rc_platform::platform::log_blackbox("ERROR", &msg);
                msg
            })?;

        let present_modes = caps.present_modes.clone();
        let mut surface_usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
            surface_usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let config = wgpu::SurfaceConfiguration {
            usage: surface_usage,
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

        let (depth_tex, depth_view) = create_depth_texture_and_view(
            &device,
            config.width,
            config.height,
            "rustcraft-depth",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let hand_depth_view = create_depth_view(&device, config.width, config.height);
        let paperdoll_depth_view = create_depth_view(&device, config.width, config.height);

        let render_width = config.width;
        let render_height = config.height;
        let ctx = Self {
            surface,
            device,
            queue,
            config,
            present_modes,
            upscaler: rc_device::upscaler::UpscalerMode::Off,
            render_width,
            render_height,
            depth_tex,
            depth_view,
            hand_depth_view,
            paperdoll_depth_view,
            supports_multi_draw_indirect,
            surface_supports_copy_src,
            minimized: size.width == 0 || size.height == 0,
            last_shader_error: None,
        };
        Ok((ctx, backend_name, adapter_name))
    }

    /// Execute external shader/pipeline creation inside paired `Validation` + `OutOfMemory` + `Internal`
    /// `wgpu::ErrorScope` guards. Never swallows errors silently.
    pub(super) fn run_in_error_scope<T>(
        &self,
        label: &str,
        build: impl FnOnce(&wgpu::Device) -> T,
    ) -> Result<T, String> {
        self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = build(&self.device);
        let validation_err = pollster::block_on(self.device.pop_error_scope());
        let oom_err = pollster::block_on(self.device.pop_error_scope());
        let internal_err = pollster::block_on(self.device.pop_error_scope());

        if let Some(err) = validation_err {
            let msg = format!("[gpu] shader/pipeline validation error ({label}): {err}");
            rc_platform::platform::log_blackbox("ERROR", &msg);
            log::error!("{msg}");
            return Err(msg);
        }
        if let Some(err) = oom_err {
            let msg = format!("[gpu] shader/pipeline out-of-memory error ({label}): {err}");
            rc_platform::platform::log_blackbox("ERROR", &msg);
            log::error!("{msg}");
            return Err(msg);
        }
        if let Some(err) = internal_err {
            let msg = format!("[gpu] shader/pipeline internal error ({label}): {err}");
            rc_platform::platform::log_blackbox("ERROR", &msg);
            log::error!("{msg}");
            return Err(msg);
        }
        Ok(value)
    }

    /// Create a WGSL shader module guarded by `wgpu::ErrorScope`.
    pub(super) fn create_shader_module_checked(
        &self,
        label: &str,
        wgsl: std::borrow::Cow<'_, str>,
    ) -> Result<wgpu::ShaderModule, String> {
        self.run_in_error_scope(label, |device| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(wgsl),
            })
        })
    }

    /// Record a shader fallback summary for UI display and blackbox logging.
    pub(super) fn record_shader_fallback(&mut self, pack_id: &str, reason: &str) {
        let summary =
            format!("Shader pack '{pack_id}' failed; reverted to built-in safe pipeline: {reason}");
        rc_platform::platform::log_blackbox("WARN", &summary);
        log::warn!("[shaders] {summary}");
        self.last_shader_error = Some(summary);
    }

    pub(super) fn clear_shader_error(&mut self) {
        self.last_shader_error = None;
    }

    pub(super) fn last_shader_error(&self) -> Option<&str> {
        self.last_shader_error.as_deref()
    }
}

impl GpuRenderer {
    pub fn last_shader_error(&self) -> Option<&str> {
        self.gpu.last_shader_error()
    }

    /// F33: Recover from `SurfaceError::Lost | Outdated` by reconfiguring the swapchain
    /// and invalidating temporal history, while strictly skipping `0x0` / minimized frames.
    pub fn reconfigure_surface(&mut self) {
        if self.is_minimized() {
            return;
        }
        rc_platform::platform::log_blackbox(
            "WARN",
            &format!(
                "Reconfiguring swapchain surface ({}x{}, {:?})",
                self.gpu.config.width, self.gpu.config.height, self.gpu.config.format
            ),
        );
        self.gpu
            .surface
            .configure(&self.gpu.device, &self.gpu.config);
        self.history_valid = false;
        self.fx_history_valid = false;
    }

    /// F33 / P0-F10-02: Handle `wgpu::SurfaceError` with automatic `Lost | Outdated` recovery,
    /// `Timeout` frame-skip, and tiered `OutOfMemory` degradation (reclaiming transient history
    /// & reconfiguring swapchain). Returns `true` if recovered/skipped safely, or `false` on OOM.
    pub fn handle_surface_error(&mut self, err: wgpu::SurfaceError, surface_size: Option<(u32, u32)>) -> bool {
        match err {
            wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated => {
                rc_platform::platform::log_blackbox(
                    "WARN",
                    &format!("Surface error ({err:?}); reconfiguring"),
                );
                if let Some((w, h)) = surface_size {
                    self.resize(w, h);
                } else {
                    self.reconfigure_surface();
                }
                true
            }
            wgpu::SurfaceError::Timeout => {
                rc_platform::platform::log_blackbox("WARN", "Surface acquire timed out; skipping frame");
                true
            }
            wgpu::SurfaceError::OutOfMemory => {
                rc_platform::platform::log_blackbox(
                    "ERROR",
                    "Surface acquire failed: OutOfMemory; invalidating temporal history & reconfiguring",
                );
                self.history_valid = false;
                self.fx_history_valid = false;
                self.reconfigure_surface();
                false
            }
            wgpu::SurfaceError::Other => {
                rc_platform::platform::log_blackbox(
                    "WARN",
                    "Surface acquire returned Other; reconfiguring",
                );
                self.reconfigure_surface();
                true
            }
        }
    }

    /// Look up a packed entity/armor texture rect and its atlas dimensions `(rect, atlas_w, atlas_h)`.
    pub fn set_upscaler(&mut self, mode: rc_device::upscaler::UpscalerMode) {
        self.gpu.upscaler = mode;
        self.rebuild_internal_targets();
    }

    pub fn internal_resolution(&self) -> (u32, u32) {
        (self.gpu.render_width, self.gpu.render_height)
    }

    fn rebuild_internal_targets(&mut self) {
        let (rw, rh) = self
            .gpu
            .upscaler
            .internal_size(self.gpu.config.width, self.gpu.config.height);
        self.gpu.render_width = rw;
        self.gpu.render_height = rh;
        let (depth_tex, depth_view) = create_depth_texture_and_view(
            &self.gpu.device,
            rw,
            rh,
            "rustcraft-depth",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        self.gpu.depth_tex = depth_tex;
        self.gpu.depth_view = depth_view;
        self.gpu.hand_depth_view = create_depth_view(&self.gpu.device, rw, rh);
        self.gpu.paperdoll_depth_view = create_depth_view(
            &self.gpu.device,
            self.gpu.config.width,
            self.gpu.config.height,
        );
        self.history_valid = false;
        if let Some(world) = self.world.as_mut() {
            let (hdr_tex, hdr_view) = create_hdr_texture_and_view(
                &self.gpu.device,
                rw,
                rh,
                "rustcraft-hdr-color",
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            );
            world.hdr_tex = hdr_tex;
            world.hdr_view = hdr_view;
            let (soc_tex, soc_view) = create_hdr_texture_and_view(
                &self.gpu.device,
                rw,
                rh,
                "rustcraft-scene-opaque-color",
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            let (sod_tex, sod_view) = create_depth_texture_and_view(
                &self.gpu.device,
                rw,
                rh,
                "rustcraft-scene-opaque-depth",
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            world.scene_opaque_color_tex = soc_tex;
            world.scene_opaque_color_view = soc_view;
            world.scene_opaque_depth_tex = sod_tex;
            world.scene_opaque_depth_view = sod_view;
            world.main_bind_group = self
                .gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rustcraft-main-bg"),
                    layout: &world.main_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: world.global_uniform_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&world.shadow_array_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&world.shadow_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&world.atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&world.entity_atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.sun.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.moon_phases.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.clouds.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.end_sky.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.rain.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.snow.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.forcefield.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 12,
                            resource: wgpu::BindingResource::Sampler(
                                &world.env_textures.sampler_clamp,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 13,
                            resource: wgpu::BindingResource::Sampler(
                                &world.env_textures.sampler_repeat,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 14,
                            resource: wgpu::BindingResource::TextureView(&world.gui_icon_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 15,
                            resource: wgpu::BindingResource::TextureView(&world.atlas_normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 16,
                            resource: wgpu::BindingResource::TextureView(
                                &world.atlas_specular_view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 17,
                            resource: wgpu::BindingResource::TextureView(&world.shadow_color_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 18,
                            resource: wgpu::BindingResource::TextureView(
                                &world.scene_opaque_color_view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 19,
                            resource: wgpu::BindingResource::TextureView(
                                &world.scene_opaque_depth_view,
                            ),
                        },
                    ],
                });
            world.paperdoll_bind_group =
                self.gpu
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rustcraft-paperdoll-bg"),
                        layout: &world.main_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: world.paperdoll_uniform_buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.shadow_array_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&world.shadow_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&world.atlas_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.entity_atlas_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.sun.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.moon_phases.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 7,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.clouds.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 8,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.end_sky.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 9,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.rain.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 10,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.snow.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 11,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.forcefield.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 12,
                                resource: wgpu::BindingResource::Sampler(
                                    &world.env_textures.sampler_clamp,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 13,
                                resource: wgpu::BindingResource::Sampler(
                                    &world.env_textures.sampler_repeat,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 14,
                                resource: wgpu::BindingResource::TextureView(&world.gui_icon_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 15,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.atlas_normal_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 16,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.atlas_specular_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 17,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.shadow_color_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 18,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.scene_opaque_color_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 19,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.scene_opaque_depth_view,
                                ),
                            },
                        ],
                    });
            world.history_views = [
                create_hdr_view(
                    &self.gpu.device,
                    self.gpu.config.width,
                    self.gpu.config.height,
                ),
                create_hdr_view(
                    &self.gpu.device,
                    self.gpu.config.width,
                    self.gpu.config.height,
                ),
            ];
            world.custom_post_views = [
                create_hdr_view(
                    &self.gpu.device,
                    self.gpu.config.width,
                    self.gpu.config.height,
                ),
                create_hdr_view(
                    &self.gpu.device,
                    self.gpu.config.width,
                    self.gpu.config.height,
                ),
            ];
            world.gtao_raw_view = create_gtao_view(&self.gpu.device, rw, rh, "rustcraft-gtao-raw");
            world.gtao_blur_view =
                create_gtao_view(&self.gpu.device, rw, rh, "rustcraft-gtao-blur");
            world.gtao_bind_group = create_gtao_bind_group(
                &self.gpu.device,
                &world.gtao_bgl,
                &world.gtao_uniform_buf,
                &self.gpu.depth_view,
            );
            world.gtao_blur_bind_group = create_gtao_blur_bind_group(
                &self.gpu.device,
                &world.gtao_blur_bgl,
                &world.gtao_uniform_buf,
                &world.gtao_raw_view,
            );
            self.fx_history_valid = false;
            let bloom_dims = [
                ((rw / 2).max(1), (rh / 2).max(1)),
                ((rw / 4).max(1), (rh / 4).max(1)),
                ((rw / 8).max(1), (rh / 8).max(1)),
                ((rw / 16).max(1), (rh / 16).max(1)),
                ((rw / 32).max(1), (rh / 32).max(1)),
            ];
            world.bloom_views = [
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[0].0,
                    bloom_dims[0].1,
                    "rustcraft-bloom-mip0",
                ),
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[1].0,
                    bloom_dims[1].1,
                    "rustcraft-bloom-mip1",
                ),
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[2].0,
                    bloom_dims[2].1,
                    "rustcraft-bloom-mip2",
                ),
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[3].0,
                    bloom_dims[3].1,
                    "rustcraft-bloom-mip3",
                ),
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[4].0,
                    bloom_dims[4].1,
                    "rustcraft-bloom-mip4",
                ),
            ];
            let bloom_src_dims = [
                (rw.max(1), rh.max(1)),
                bloom_dims[0],
                bloom_dims[1],
                bloom_dims[2],
                bloom_dims[3],
            ];
            for i in 0..5 {
                let u = BloomUniform {
                    params: [
                        1.0 / bloom_src_dims[i].0 as f32,
                        1.0 / bloom_src_dims[i].1 as f32,
                        if i == 0 { 1.0 } else { 0.0 },
                        1.0,
                    ],
                };
                self.gpu.queue.write_buffer(
                    &world.bloom_down_uniforms[i],
                    0,
                    bytemuck::bytes_of(&u),
                );
            }
            for i in 0..4 {
                let (sw, sh) = bloom_dims[i + 1];
                let u = BloomUniform {
                    params: [1.0 / sw as f32, 1.0 / sh as f32, 0.0, 1.25],
                };
                self.gpu
                    .queue
                    .write_buffer(&world.bloom_up_uniforms[i], 0, bytemuck::bytes_of(&u));
            }
            world.bloom_down_bgs = [
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_down_uniforms[0],
                    &world.hdr_view,
                    &world.post_sampler,
                    "rustcraft-bloom-down-bg0",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_down_uniforms[1],
                    &world.bloom_views[0],
                    &world.post_sampler,
                    "rustcraft-bloom-down-bg1",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_down_uniforms[2],
                    &world.bloom_views[1],
                    &world.post_sampler,
                    "rustcraft-bloom-down-bg2",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_down_uniforms[3],
                    &world.bloom_views[2],
                    &world.post_sampler,
                    "rustcraft-bloom-down-bg3",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_down_uniforms[4],
                    &world.bloom_views[3],
                    &world.post_sampler,
                    "rustcraft-bloom-down-bg4",
                ),
            ];
            world.bloom_up_bgs = [
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_up_uniforms[0],
                    &world.bloom_views[1],
                    &world.post_sampler,
                    "rustcraft-bloom-up-bg0",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_up_uniforms[1],
                    &world.bloom_views[2],
                    &world.post_sampler,
                    "rustcraft-bloom-up-bg1",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_up_uniforms[2],
                    &world.bloom_views[3],
                    &world.post_sampler,
                    "rustcraft-bloom-up-bg2",
                ),
                create_bloom_bind_group(
                    &self.gpu.device,
                    &world.bloom_bgl,
                    &world.bloom_up_uniforms[3],
                    &world.bloom_views[4],
                    &world.post_sampler,
                    "rustcraft-bloom-up-bg3",
                ),
            ];
            world.exposure_bgs = [
                create_exposure_bind_group(
                    &self.gpu.device,
                    &world.exposure_bgl,
                    &world.exposure_uniform_buf,
                    &world.bloom_views[4],
                    &world.post_sampler,
                    &world.exposure_views[0],
                ),
                create_exposure_bind_group(
                    &self.gpu.device,
                    &world.exposure_bgl,
                    &world.exposure_uniform_buf,
                    &world.bloom_views[4],
                    &world.post_sampler,
                    &world.exposure_views[1],
                ),
            ];
            world.godray_views = [
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[0].0,
                    bloom_dims[0].1,
                    "rustcraft-godray-0",
                ),
                create_bloom_mip_view(
                    &self.gpu.device,
                    bloom_dims[0].0,
                    bloom_dims[0].1,
                    "rustcraft-godray-1",
                ),
            ];
            world.volumetric_bgs = [
                create_volumetric_bind_group(
                    &self.gpu.device,
                    &world.volumetric_bgl,
                    &world.volumetric_uniform_buf,
                    &self.gpu.depth_view,
                    &world.shadow_array_view,
                    &world.shadow_sampler,
                    &world.godray_views[0],
                    &world.post_sampler,
                ),
                create_volumetric_bind_group(
                    &self.gpu.device,
                    &world.volumetric_bgl,
                    &world.volumetric_uniform_buf,
                    &self.gpu.depth_view,
                    &world.shadow_array_view,
                    &world.shadow_sampler,
                    &world.godray_views[1],
                    &world.post_sampler,
                ),
            ];
            world.dynamic_mask_view = create_dynamic_mask_view(&self.gpu.device, rw, rh);
            world.post_bind_groups = [
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.hdr_view,
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[0],
                    &world.exposure_views[0],
                ),
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.hdr_view,
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[1],
                    &world.exposure_views[1],
                ),
            ];
            world.post_history_bind_groups = [
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.history_views[0],
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[0],
                    &world.exposure_views[0],
                ),
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.history_views[1],
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[1],
                    &world.exposure_views[1],
                ),
            ];
            world.custom_post_bind_groups = [
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.custom_post_views[0],
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[0],
                    &world.exposure_views[0],
                ),
                create_post_bind_group(
                    &self.gpu.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.custom_post_views[1],
                    &world.post_sampler,
                    &world.gtao_blur_view,
                    &world.bloom_views[0],
                    &world.godray_views[1],
                    &world.exposure_views[1],
                ),
            ];
            world.taa_bind_groups = [
                create_taa_bind_group(
                    &self.gpu.device,
                    &world.taa_bgl,
                    &world.taa_uniform_buf,
                    &world.hdr_view,
                    &world.history_views[0],
                    &self.gpu.depth_view,
                    &world.post_sampler,
                    &world.dynamic_mask_view,
                    &self.gpu.hand_depth_view,
                ),
                create_taa_bind_group(
                    &self.gpu.device,
                    &world.taa_bgl,
                    &world.taa_uniform_buf,
                    &world.hdr_view,
                    &world.history_views[1],
                    &self.gpu.depth_view,
                    &world.post_sampler,
                    &world.dynamic_mask_view,
                    &self.gpu.hand_depth_view,
                ),
            ];
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        let next = select_present_mode(&self.gpu.present_modes, vsync);
        if self.gpu.config.present_mode != next {
            self.gpu.config.present_mode = next;
            if !self.is_minimized() {
                self.gpu
                    .surface
                    .configure(&self.gpu.device, &self.gpu.config);
            }
        }
    }

    /// F33: Returns `true` when the window is minimized or has a `0x0` swapchain extent.
    pub fn is_minimized(&self) -> bool {
        self.gpu.minimized || self.gpu.config.width == 0 || self.gpu.config.height == 0
    }

    /// N09 (v178): Total GPU memory allocated by the Section `GpuSlabArena` pool (bytes).
    pub fn slab_pool_bytes(&self) -> usize {
        self.world
            .as_ref()
            .map(|w| w.slab_arena.allocated_pool_bytes())
            .unwrap_or(self.mega_vbo_bytes)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            self.gpu.minimized = true;
            return;
        }
        if !self.gpu.minimized && self.gpu.config.width == width && self.gpu.config.height == height
        {
            return;
        }
        self.gpu.minimized = false;
        self.gpu.config.width = width;
        self.gpu.config.height = height;
        self.gpu
            .surface
            .configure(&self.gpu.device, &self.gpu.config);
        self.rebuild_internal_targets();
    }

    pub fn aspect(&self) -> f32 {
        self.gpu.config.width as f32 / self.gpu.config.height.max(1) as f32
    }
}

/// Select the highest-efficiency native GPU backend priority for the current OS:
/// - **macOS**: Metal (native Apple GPU API, lowest overhead on Apple Silicon & Intel)
/// - **Windows**: DirectX 12 primary, with Vulkan fallback
/// - **Linux / BSD**: Vulkan primary, with OpenGL/GLES fallback for older/VM GPUs
///
/// Supports optional override via `--backend <auto|metal|dx12|vulkan|gl>` or `RUSTCRAFT_GPU_BACKEND`.
pub fn preferred_gpu_backends(override_name: Option<&str>) -> Vec<(&'static str, wgpu::Backends)> {
    let env_val = std::env::var("RUSTCRAFT_BACKEND")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("RUSTCRAFT_GPU_BACKEND").ok());
    let requested = override_name
        .or(env_val.as_deref())
        .map(|s| s.trim().to_ascii_lowercase());

    if let Some(req) = requested.as_deref() {
        match req {
            "metal" => return vec![("Metal", wgpu::Backends::METAL)],
            "dx12" | "d3d12" => return vec![("DirectX 12", wgpu::Backends::DX12)],
            "vulkan" | "vk" => return vec![("Vulkan", wgpu::Backends::VULKAN)],
            "gl" | "opengl" | "gles" => return vec![("OpenGL/GLES", wgpu::Backends::GL)],
            _ => {}
        }
    }

    // N48 (v217): Default to wgpu::Backends::PRIMARY (+ PowerPreference::HighPerformance) with OS fallbacks.
    #[cfg(target_os = "macos")]
    {
        vec![
            ("Primary (Metal)", wgpu::Backends::PRIMARY),
            ("Metal", wgpu::Backends::METAL),
            ("Vulkan", wgpu::Backends::VULKAN),
        ]
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            ("DirectX 12", wgpu::Backends::DX12),
            ("Vulkan", wgpu::Backends::VULKAN),
            ("Primary (DX12/Vulkan)", wgpu::Backends::PRIMARY),
            ("OpenGL/GLES", wgpu::Backends::GL),
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        vec![
            ("Primary (Vulkan)", wgpu::Backends::PRIMARY),
            ("Vulkan", wgpu::Backends::VULKAN),
            ("OpenGL/GLES", wgpu::Backends::GL),
        ]
    }
}
