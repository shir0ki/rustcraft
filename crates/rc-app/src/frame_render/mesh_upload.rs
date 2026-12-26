//! Bounded per-frame chunk mesh GPU upload, server favicon upload, and async atlas hot-reload.
//!
//! Separated from `frame_render.rs` so frame-budgeted streaming uploads stay isolated from
//! scene/HUD pass orchestration.

use crate::*;

impl App {
    /// Drain completed section meshes from `async_mesher` within per-frame count, byte (4 MiB),
    /// and wall-time (2 ms) budgets. Returns the elapsed upload time in milliseconds.
    pub(super) fn upload_pending_section_meshes(&mut self) -> f32 {
        let mesh_upload_t0 = Instant::now();
        let mesh_budget = if self.settings.video.defer_chunk_updates {
            8
        } else {
            24
        };
        const MAX_MESH_UPLOAD_BYTES_PER_FRAME: usize = 4 * 1024 * 1024;
        let mut uploaded_bytes: usize = 0;
        let mut uploaded_count: usize = 0;
        while uploaded_count < mesh_budget {
            let batch = self.async_mesher.try_recv_batch(1);
            let Some((sp, sm)) = batch.into_iter().next() else {
                break;
            };
            let approx_bytes = (sm.vertices.len() + sm.water_vertices.len()) * 16
                + (sm.indices.len() + sm.water_indices.len()) * 4;
            let tints = self.resolve_section_biome_tints(sp);
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.upsert_section_mesh(sp, &sm, tints);
            }
            if sm.is_empty() {
                self.mesh_cache.remove(&sp);
            } else {
                self.mesh_cache.insert(sp, sm);
            }
            uploaded_bytes = uploaded_bytes.saturating_add(approx_bytes);
            uploaded_count += 1;
            if uploaded_bytes >= MAX_MESH_UPLOAD_BYTES_PER_FRAME
                || mesh_upload_t0.elapsed().as_secs_f32() >= 0.002
            {
                break;
            }
        }
        mesh_upload_t0.elapsed().as_secs_f32() * 1000.0
    }

    /// Upload any newly pinged server favicons and apply completed background atlas reloads.
    pub(super) fn poll_pending_favicons_and_atlas_reload(&mut self) {
        if let Some(renderer) = self.renderer.as_ref() {
            for (srv_idx, fw, fh, frgba) in self.server_pinger.take_pending_favicons() {
                if let Some(spr) = renderer.upload_server_favicon(srv_idx, fw, fh, &frgba) {
                    self.inventory
                        .hud_sprites
                        .server_favicons
                        .insert(srv_idx, spr);
                }
            }
        }
        if let Some(rx) = &self.atlas_reload_rx {
            if let Ok((atlas, compiled_models, server_uuid, toast)) = rx.try_recv() {
                self.atlas_reload_rx = None;
                self.registry.set_compiled_models(compiled_models);
                self.invalidate_registry_arc();
                self.inventory.bind_atlas(&atlas, &self.registry);
                self.ranged_tiles = atlas.ranged_weapon_tiles();
                self.dynamic_item_tiles = atlas.dynamic_item_tiles();
                self.last_compass_frame = None;
                self.last_recovery_frame = None;
                self.last_clock_frame = None;
                let ok = if let Some(renderer) = self.renderer.as_mut() {
                    renderer.hot_reload_atlas(&atlas)
                } else {
                    true
                };
                if ok {
                    // Re-enqueue loaded sections into PriorityMeshPool with the refreshed compiled JSON models.
                    // MERGE-GATE HOOK: App::registry is owned by value in app/state.rs; converting it to
                    // Arc<BlockRegistry> would eliminate this one-time reload clone completely.
                    let sections = self.world.section_positions();
                    if !sections.is_empty() {
                        let reg_arc = self.shared_registry();
                        let batch = sections.into_iter().map(|sp| {
                            let window = std::sync::Arc::new(self.world.section_window(sp));
                            (sp, window, std::sync::Arc::clone(&reg_arc))
                        });
                        self.async_mesher.submit_batch(batch);
                    }
                    self.set_toast(toast);
                }
                if let Some(uuid) = server_uuid {
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, if ok { 0 } else { 6 });
                    }
                }
            }
        }
    }
}
