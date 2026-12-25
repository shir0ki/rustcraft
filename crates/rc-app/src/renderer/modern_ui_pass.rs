//! Dedicated `egui` modern management UI render pass.
//!
//! Never invoked during normal in-game 3D rendering or vanilla pixel HUD frames.

use super::GpuRenderer;

impl GpuRenderer {
    /// Render the minimal-dark `egui` management overlay onto `target_view`.
    pub(crate) fn encode_modern_ui_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        window: &winit::window::Window,
        build_ui: impl FnMut(&egui::Context),
    ) {
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.gpu.config.width.max(1), self.gpu.config.height.max(1)],
            pixels_per_point: window.scale_factor() as f32,
        };
        let _ = self.ensure_modern_ui(window);
        let ui = self.modern_ui.as_mut().expect("modern_ui initialized");
        let raw_input = ui.state.take_egui_input(window);
        let full_output = ui.ctx.run(raw_input, build_ui);
        ui.state
            .handle_platform_output(window, full_output.platform_output);
        let tris = ui
            .ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        for (id, image_delta) in &full_output.textures_delta.set {
            ui.renderer
                .update_texture(&self.gpu.device, &self.gpu.queue, *id, image_delta);
        }
        ui.renderer.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            encoder,
            &tris,
            &screen_descriptor,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-egui-modern-ui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut pass = pass.forget_lifetime();
            ui.renderer.render(&mut pass, &tris, &screen_descriptor);
        }
        for id in &full_output.textures_delta.free {
            ui.renderer.free_texture(id);
        }
    }
}
