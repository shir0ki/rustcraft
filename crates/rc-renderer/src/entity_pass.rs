use glam::{Mat4, Vec3};

use rc_gameplay::camera::Camera;
use rc_entity_meshes::entity_meshes::{
    append_arrow, append_block_entity, append_dropped_item, append_first_person_hand,
    append_lightning_bolt, append_precip_curtain, append_voxel_humanoid, append_world_border_walls,
};

use super::GpuRenderer;
use super::atlas_gpu::extrude_atlas_tile;
use super::hud_geom::append_voxel_outline_lines;
use super::types::{
    EntityRenderInfo, EntityVertex, GpuGlobals, HeldItemRenderInfo, LineVertex, UiOverlayData,
};

pub(super) struct EntityPassUploads {
    pub(super) cam_frustum: rc_mesh::frustum::FrustumPlanes,
    pub(super) entity_count: u32,
    /// Kept at 0 during `chunk_pass` Pass 1a so particles render after translucent entities (F32).
    pub(super) particle_count: u32,
    /// Particle count deferred to Pass 1c (`record_particles_and_border_pass`).
    pub(super) deferred_particle_count: u32,
    /// Translucent entity/weather/contact-shadow vertex count drawn in Pass 1b (excludes world border walls).
    pub(super) entity_translucent_count: u32,
    /// Total vertices uploaded to `entity_translucent_vb` (translucent entities + world border walls).
    pub(super) total_translucent_count: u32,
    /// Sub-range inside `entity_translucent_vb` for World Border forcefield walls drawn in Pass 1c.
    pub(super) world_border_range: std::ops::Range<u32>,
    pub(super) entity_shadow_count: u32,
    pub(super) show_in_game_hud: bool,
    pub(super) is_first_person: bool,
    pub(super) hand_count: u32,
    /// Kept at 0 during `chunk_pass` Pass 1b so border/outline lines render in Pass 1c (F32).
    pub(super) line_count: u32,
    /// Line vertex count deferred to Pass 1c (`record_particles_and_border_pass`).
    pub(super) deferred_line_count: u32,
}

impl GpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_entity_pass_geometry(
        &mut self,
        camera: &Camera,
        unjittered_vp: Mat4,
        light_view_proj: Mat4,
        target_block: Option<([i32; 3], &[[f32; 6]])>,
        entities: &[EntityRenderInfo],
        block_entities: &[rc_entity_meshes::block_entities::BlockEntityRenderInfo],
        dropped_items: &[rc_gameplay::drops::DroppedItemRender],
        arrows: &[rc_gameplay::projectiles::ArrowRender],
        particles: &[rc_gameplay::particles::Particle],
        precip_columns: &[rc_gameplay::weather::PrecipColumn],
        lightning_bolts: &[rc_gameplay::weather::LightningBolt],
        held_item: HeldItemRenderInfo,
        overlay: &UiOverlayData<'_>,
        sample_world_light: impl Fn([f32; 3]) -> (u8, u8),
    ) -> EntityPassUploads {
        let world = self.world.as_ref().expect("world initialized");
        self.scratch.begin_frame();
        let line_verts = &mut self.scratch.line_verts;
        if let Some((blk, boxes)) = target_block
            .filter(|_| !(overlay.hide_hud && overlay.screen == rc_ui::ScreenState::InGame))
        {
            append_voxel_outline_lines(line_verts, blk, boxes);
        }
        let mut entity_verts = std::mem::take(&mut self.scratch.entity_verts);
        let mut entity_translucent_verts =
            std::mem::take(&mut self.scratch.entity_translucent_verts);
        let mut entity_shadow_verts = std::mem::take(&mut self.scratch.entity_shadow_verts);
        let mut entity_tmp_verts = std::mem::take(&mut self.scratch.entity_tmp_verts);
        let needed_ent = entities.len() * 216 + particles.len() * 6 + precip_columns.len() * 6;
        if entity_verts.capacity() < needed_ent {
            entity_verts.reserve(needed_ent - entity_verts.len());
        }
        let is_vanilla_mode = overlay.shader_params.world_params[0] <= 0.5;
        let cam_frustum =
            rc_mesh::frustum::FrustumPlanes::from_view_proj(unjittered_vp.to_cols_array_2d());
        let shadow_frustum_ent =
            rc_mesh::frustum::FrustumPlanes::from_view_proj(light_view_proj.to_cols_array_2d());
        let entity_atlas_lookup = rc_entity_meshes::entity_meshes::EntityAtlasLookup {
            rects: &world.entity_atlas_rects,
            width: world.entity_atlas_width,
            height: world.entity_atlas_height,
        };
        let mut contact_shadows = std::mem::take(&mut self.scratch.contact_shadows);
        for ent in entities {
            let is_invisible = (ent.metadata_flags & 0x20) != 0;
            if is_invisible && (ent.metadata_flags & 0x41) == 0 {
                continue; // Vanilla Invisible entity flag (no glowing or fire)
            }
            // W30: Independent camera-frustum & light-frustum sphere culling (with giant mob radius headroom)
            let (sphere_c, sphere_r) = rc_entity_meshes::entity_meshes::entity_cull_bounding_sphere(
                ent.entity_kind,
                ent.pos,
            );
            let in_cam = !overlay.video_settings.use_entity_culling
                || cam_frustum.intersects_sphere(sphere_c, sphere_r);
            let in_shadow =
                !is_vanilla_mode && shadow_frustum_ent.intersects_sphere(sphere_c, sphere_r);
            if !in_cam && !in_shadow {
                continue;
            }
            entity_tmp_verts.clear();
            if !is_invisible {
                append_voxel_humanoid(&mut entity_tmp_verts, ent, Some(&entity_atlas_lookup));
            }
            let origin = Vec3::new(ent.pos[0], ent.pos[1], ent.pos[2]);
            // W60: Full third-person F5 dual-hand rendering (left/right mirror, 3D blocks, shield block, ranged draw, offhand)
            if !is_invisible
                && camera.perspective != rc_gameplay::camera::CameraPerspective::FirstPerson
                && ent.entity_kind == rc_entity_meshes::EntityKind::Player
                && (held_item.occupied || held_item.offhand.occupied)
            {
                let crouch = (ent.metadata_flags & 0x02) != 0 && (ent.metadata_flags & 0x90) == 0;
                rc_entity_meshes::entity_meshes::append_third_person_player_hands(
                    &mut entity_tmp_verts,
                    origin,
                    ent.yaw,
                    crouch,
                    held_item,
                    overlay.held_block_quads,
                    Some(&entity_atlas_lookup),
                );
            }
            for v in &mut entity_tmp_verts {
                v.apply_light_and_hurt(ent.sky_light, ent.block_light, ent.hurt_flash);
            }
            if in_cam {
                rc_entity_meshes::entity_meshes::partition_entity_vertices(
                    &entity_tmp_verts,
                    &mut entity_verts,
                    &mut entity_translucent_verts,
                );
                // Vanilla 3D burning fire overlay for entities with metadata flag 0x01 (On Fire)
                if (ent.metadata_flags & 0x01) != 0 {
                    rc_entity_meshes::entity_meshes::append_burning_entity_fire_overlay(
                        &mut entity_verts,
                        ent,
                        camera.pos,
                        world.fire_tiles,
                        held_item.weapon_time,
                    );
                }
                // F21 (v101): Lightweight silhouette glowing outline for metadata flag 0x40 using scoreboard team color.
                if (ent.metadata_flags & 0x40) != 0 {
                    let player_name =
                        if ent.entity_kind == rc_entity_meshes::EntityKind::Player {
                        overlay
                            .mp_hud
                            .players
                            .get(&ent.uuid)
                            .map(|p| p.name.as_str())
                            .or_else(|| {
                                (ent.uuid == [0u8; 16] && !overlay.local_username.is_empty())
                                    .then_some(overlay.local_username)
                            })
                    } else {
                        None
                    };
                    let glow_rgb = overlay
                        .teams
                        .resolve_entity_glow_color(player_name, ent.uuid);
                    rc_entity_meshes::entity_meshes::append_glowing_outline_hull(
                        &entity_tmp_verts,
                        &mut entity_verts,
                        glow_rgb,
                    );
                }
                if is_vanilla_mode {
                    if let Some(gy) = ent.ground_y {
                        let h_above = (ent.pos[1] - gy).max(0.0);
                        if h_above < 6.0 && ent.shadow_radius > 0.05 {
                            let r = ent.shadow_radius * (1.0 - h_above * 0.11).max(0.28);
                            let light_vis = ((ent.sky_light.max(ent.block_light) as f32) / 15.0)
                                .clamp(0.18, 1.0);
                            let strength = 0.50 * (1.0 - h_above / 6.0) * light_vis;
                            contact_shadows.push((
                                [ent.pos[0], gy + 0.008, ent.pos[2]],
                                r,
                                strength,
                            ));
                        }
                    }
                }
            }
            if in_shadow {
                // Only opaque/cutout body parts cast solid shadows (even when entity is behind camera)
                for tri in entity_tmp_verts.chunks_exact(3) {
                    if !rc_entity_meshes::entity_meshes::is_translucent_entity_vertex(&tri[0]) {
                        entity_shadow_verts.extend_from_slice(tri);
                    }
                }
            }
        }
        for be in block_entities {
            entity_tmp_verts.clear();
            append_block_entity(&mut entity_tmp_verts, be, Some(&entity_atlas_lookup));
            let bp = match be {
                rc_entity_meshes::block_entities::BlockEntityRenderInfo::ChestLid { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Bed { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::ShulkerBox { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Banner { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Bell { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Beacon { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Conduit { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Head { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::DecoratedPot { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::EnchantingBook { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::SignPost { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Campfire { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::MovingPiston { pos, .. }
                | rc_entity_meshes::block_entities::BlockEntityRenderInfo::Spawner { pos, .. } => [
                    pos[0] as f32 + 0.5,
                    pos[1] as f32 + 0.5,
                    pos[2] as f32 + 0.5,
                ],
            };
            let (sky, blk) = sample_world_light(bp);
            for v in &mut entity_tmp_verts {
                v.apply_light_and_hurt(sky, blk, 0.0);
            }
            rc_entity_meshes::entity_meshes::partition_entity_vertices(
                &entity_tmp_verts,
                &mut entity_verts,
                &mut entity_translucent_verts,
            );
        }
        {
            let mut cache_borrow = world.extruded_item_cache.borrow_mut();
            for di in dropped_items {
                let v_start = entity_verts.len();
                let extruded_ref = if di.is_extruded_item && di.tile_idx > 0 {
                    let rgba = &world.atlas_rgba;
                    let w = world.atlas_width;
                    let h = world.atlas_height;
                    let tid = di.tile_idx;
                    let entry = cache_borrow
                        .entry(tid)
                        .or_insert_with(|| extrude_atlas_tile(rgba, w, h, tid));
                    Some(entry.as_slice())
                } else {
                    None
                };
                append_dropped_item(&mut entity_verts, *di, extruded_ref);
                let (sky, blk) = sample_world_light(di.pos.to_array());
                for v in &mut entity_verts[v_start..] {
                    v.apply_light_and_hurt(sky, blk, 0.0);
                }
            }
        }
        for ar in arrows {
            entity_tmp_verts.clear();
            append_arrow(&mut entity_tmp_verts, *ar, Some(&entity_atlas_lookup));
            let (sky, blk) = sample_world_light(ar.pos.to_array());
            for v in &mut entity_tmp_verts {
                v.apply_light_and_hurt(sky, blk, 0.0);
            }
            rc_entity_meshes::entity_meshes::partition_entity_vertices(
                &entity_tmp_verts,
                &mut entity_verts,
                &mut entity_translucent_verts,
            );
        }
        let mut particle_instances = std::mem::take(&mut self.scratch.particle_instances);
        let cam_fwd = camera.forward();
        let cam_pos_arr = camera.pos.to_array();
        for pt in particles {
            // 1.21.9: Cull particles outside player's view frustum/range
            if !rc_gameplay::particles::ParticleStore::is_particle_in_view(
                pt.pos, camera.pos, cam_fwd, 64.0,
            ) {
                continue;
            }
            let (sky, blk) = if pt.emissive {
                (15, 15)
            } else {
                sample_world_light(pt.pos.to_array())
            };
            particle_instances.push(pt.build_instance(
                &world.particle_defs,
                &world.entity_atlas_rects,
                (world.entity_atlas_width, world.entity_atlas_height),
                sky,
                blk,
            ));
        }
        // P1-F1-01: Sort translucent particle instances back-to-front relative to the camera
        // so overlapping smoke/bubble/flame particles blend cleanly without depth-order popping.
        if particle_instances.len() > 1 {
            particle_instances.sort_unstable_by(|a, b| {
                let da = (a.pos_half[0] - cam_pos_arr[0]).powi(2)
                    + (a.pos_half[1] - cam_pos_arr[1]).powi(2)
                    + (a.pos_half[2] - cam_pos_arr[2]).powi(2);
                let db = (b.pos_half[0] - cam_pos_arr[0]).powi(2)
                    + (b.pos_half[1] - cam_pos_arr[1]).powi(2)
                    + (b.pos_half[2] - cam_pos_arr[2]).powi(2);
                db.total_cmp(&da)
            });
        }
        // P0-4 (v10): Render multiplayer `BlockDestruction (0x06)` cracks using official
        // `destroy_stage_0..9.png` block-face overlays in the translucent entity pass.
        if !overlay.remote_block_cracks.is_empty() {
            append_remote_block_crack_meshes(
                &mut entity_translucent_verts,
                overlay.remote_block_cracks,
                &world.destroy_stages,
                &sample_world_light,
            );
        }
        // W43: Emit roof-clamped camera-facing `rain.png` / `snow.png` precipitation curtains
        for col in precip_columns {
            append_precip_curtain(&mut entity_translucent_verts, col, camera.pos);
        }
        // W44: Emit active 3D forked lightning bolts in translucent pass
        for bolt in lightning_bolts {
            let intensity = bolt.flash_intensity();
            if intensity > 0.01 {
                append_lightning_bolt(
                    &mut entity_translucent_verts,
                    bolt.pos,
                    bolt.seed,
                    intensity,
                );
            }
        }
        // W22/W30: 1:1 Vanilla circular contact shadow decals in depth-write-OFF translucent pass
        for &(center, radius, strength) in &contact_shadows {
            let [cx, cy, cz] = center;
            let p0 = [cx - radius, cy, cz - radius];
            let p1 = [cx - radius, cy, cz + radius];
            let p2 = [cx + radius, cy, cz + radius];
            let p3 = [cx + radius, cy, cz - radius];
            let mk = |pos: [f32; 3], uv: [f32; 2]| EntityVertex {
                pos,
                normal: [0.0, 1.0, 0.0],
                color: [strength, 0.0, 0.0],
                uv,
                tex_mode: 6u32,
                tex_id: 0,
            };
            entity_translucent_verts.push(mk(p0, [0.0, 0.0]));
            entity_translucent_verts.push(mk(p1, [0.0, 1.0]));
            entity_translucent_verts.push(mk(p2, [1.0, 1.0]));
            entity_translucent_verts.push(mk(p0, [0.0, 0.0]));
            entity_translucent_verts.push(mk(p2, [1.0, 1.0]));
            entity_translucent_verts.push(mk(p3, [1.0, 0.0]));
        }
        // F32: Partition World Border forcefield walls at the tail of `entity_translucent_vb`
        // so Pass 1b renders translucent entities first and Pass 1c renders particles -> world border.
        let border_start = entity_translucent_verts.len() as u32;
        append_world_border_walls(
            &mut entity_translucent_verts,
            overlay.world_border,
            camera.pos,
        );
        let entity_count =
            self.scratch
                .entity_vb
                .upload(&self.gpu.device, &self.gpu.queue, &entity_verts);
        let deferred_particle_count =
            self.scratch
                .particle_vb
                .upload(&self.gpu.device, &self.gpu.queue, &particle_instances);
        self.scratch.particle_instances = particle_instances;
        let total_translucent_count = self.scratch.entity_translucent_vb.upload(
            &self.gpu.device,
            &self.gpu.queue,
            &entity_translucent_verts,
        );
        let entity_translucent_count = border_start.min(total_translucent_count);
        let world_border_range = entity_translucent_count..total_translucent_count;
        let entity_shadow_count = self.scratch.entity_shadow_vb.upload(
            &self.gpu.device,
            &self.gpu.queue,
            &entity_shadow_verts,
        );
        self.scratch.entity_verts = entity_verts;
        self.scratch.entity_translucent_verts = entity_translucent_verts;
        self.scratch.entity_shadow_verts = entity_shadow_verts;
        self.scratch.entity_tmp_verts = entity_tmp_verts;
        self.scratch.contact_shadows = contact_shadows;

        let show_in_game_hud = matches!(
            overlay.screen,
            rc_ui::ScreenState::InGame | rc_ui::ScreenState::Chat
        ) && !(overlay.hide_hud
            && overlay.screen == rc_ui::ScreenState::InGame);
        let is_first_person = camera.perspective == rc_gameplay::camera::CameraPerspective::FirstPerson;
        if show_in_game_hud && is_first_person && overlay.screen_filters.spyglass_zoom < 0.35 {
            let mut cache_borrow = world.extruded_item_cache.borrow_mut();
            let extruded_ref =
                if held_item.occupied && held_item.block_state.is_none() && held_item.is_tool {
                    let tid = held_item.tile_idx;
                    let w = world.atlas_width;
                    let h = world.atlas_height;
                    let rgba = &world.atlas_rgba;
                    let quads = cache_borrow
                        .entry(tid)
                        .or_insert_with(|| extrude_atlas_tile(rgba, w, h, tid));
                    if quads.is_empty() {
                        None
                    } else {
                        Some(quads.as_slice())
                    }
                } else {
                    None
                };
            let h_start = self.scratch.hand_verts.len();
            append_first_person_hand(
                &mut self.scratch.hand_verts,
                camera,
                held_item,
                extruded_ref,
                overlay.held_block_quads,
                Some(&entity_atlas_lookup),
            );
            let (h_sky, h_blk) = sample_world_light(camera.pos.to_array());
            for v in &mut self.scratch.hand_verts[h_start..] {
                v.apply_light_and_hurt(h_sky, h_blk, 0.0);
            }
        }
        // W59: Real 3D extruded Totem of Undying pop-up rendered in Pass 1.5 (visible in both FP & F5)
        if show_in_game_hud && overlay.totem_anim.active() {
            if let Some(totem_tid) = overlay.totem_tile_idx {
                let mut cache_borrow = world.extruded_item_cache.borrow_mut();
                let w = world.atlas_width;
                let h = world.atlas_height;
                let rgba = &world.atlas_rgba;
                let quads = cache_borrow
                    .entry(totem_tid)
                    .or_insert_with(|| extrude_atlas_tile(rgba, w, h, totem_tid));
                let ext_ref = if quads.is_empty() {
                    None
                } else {
                    Some(quads.as_slice())
                };
                rc_entity_meshes::entity_meshes::append_totem_pop_3d(
                    &mut self.scratch.hand_verts,
                    camera,
                    overlay.totem_anim,
                    totem_tid,
                    ext_ref,
                );
            }
        }
        let hand_count = self.scratch.hand_vb.upload(
            &self.gpu.device,
            &self.gpu.queue,
            &self.scratch.hand_verts,
        );
        {
            let mut colored_lines: Vec<([f32; 3], [f32; 4])> = Vec::new();
            if overlay.debug_chunk_borders {
                rc_platform::debug_overlays::append_chunk_borders_colored(
                    &mut colored_lines,
                    camera.pos.to_array(),
                );
            }
            if overlay.debug_hitboxes && !overlay.hitbox_entities.is_empty() {
                rc_platform::debug_overlays::append_entity_hitboxes_colored(
                    &mut colored_lines,
                    overlay.hitbox_entities,
                );
            }
            for (pos, color) in colored_lines {
                self.scratch.line_verts.push(LineVertex { pos, color });
            }

            let dbg_pts = &mut self.scratch.dbg_pts;
            dbg_pts.clear();
            overlay
                .world_border
                .append_border_lines(dbg_pts, camera.pos.to_array());
            for &p in dbg_pts.iter() {
                self.scratch.line_verts.push(LineVertex {
                    pos: p,
                    color: rc_platform::debug_overlays::COLOR_WORLD_BORDER_CYAN,
                });
            }

            if !overlay.remote_block_cracks.is_empty()
                && world.destroy_stages.iter().all(|&t| t == 0)
            {
                dbg_pts.clear();
                rc_platform::debug_overlays::append_block_crack_wireframes(
                    dbg_pts,
                    overlay.remote_block_cracks,
                );
                for &p in dbg_pts.iter() {
                    self.scratch.line_verts.push(LineVertex {
                        pos: p,
                        color: rc_platform::debug_overlays::COLOR_CRACK_DARK,
                    });
                }
            }
        }
        let deferred_line_count = self.scratch.line_vb.upload(
            &self.gpu.device,
            &self.gpu.queue,
            &self.scratch.line_verts,
        );

        EntityPassUploads {
            cam_frustum,
            entity_count,
            particle_count: 0,
            deferred_particle_count,
            entity_translucent_count,
            total_translucent_count,
            world_border_range,
            entity_shadow_count,
            show_in_game_hud,
            is_first_person,
            hand_count,
            line_count: 0,
            deferred_line_count,
        }
    }

    /// F32: Dedicated Pass 1c enforcing canonical draw order:
    /// Terrain -> Opaque Entities -> 3D Clouds -> Water/Stained Glass -> Translucent Entities
    /// -> Particles & World Border/Outlines (this pass) -> First-Person Hand.
    pub(super) fn record_particles_and_border_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        ent: &EntityPassUploads,
    ) {
        let Some(world) = self.world.as_ref() else {
            return;
        };
        let has_particles = ent.deferred_particle_count > 0;
        let has_border = !ent.world_border_range.is_empty();
        let has_lines = ent.deferred_line_count > 0;
        if !has_particles && !has_border && !has_lines {
            return;
        }
        let mut draw_calls = 0u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-particles-border-pass"),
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
            if let Some(pslice) = self
                .scratch
                .particle_vb
                .slice_for::<rc_gameplay::particles::ParticleInstance>(ent.deferred_particle_count)
            {
                pass.set_pipeline(&world.particle_instanced_pipeline);
                pass.set_vertex_buffer(0, world.particle_quad_vbo.slice(..));
                pass.set_vertex_buffer(1, pslice);
                pass.set_index_buffer(world.particle_quad_ibo.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..6, 0, 0..ent.deferred_particle_count);
                draw_calls += 1;
            }
            if has_border {
                if let Some(tslice) = self
                    .scratch
                    .entity_translucent_vb
                    .slice_for::<EntityVertex>(ent.total_translucent_count)
                {
                    pass.set_pipeline(&world.entity_translucent_pipeline);
                    pass.set_vertex_buffer(0, tslice);
                    pass.draw(ent.world_border_range.clone(), 0..1);
                    draw_calls += 1;
                }
            }
            if let Some(lslice) = self
                .scratch
                .line_vb
                .slice_for::<LineVertex>(ent.deferred_line_count)
            {
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                pass.set_pipeline(&world.line_pipeline);
                pass.set_vertex_buffer(0, lslice);
                pass.draw(0..ent.deferred_line_count, 0..1);
                draw_calls += 1;
            }
        }
        self.last_draw_calls += draw_calls;
    }

    pub(super) fn record_hand_pass(&self, encoder: &mut wgpu::CommandEncoder, hand_count: u32) {
        let Some(world) = self.world.as_ref() else {
            return;
        };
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
                    view: &self.gpu.hand_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_viewport(
                0.0,
                0.0,
                self.gpu.render_width.max(1) as f32,
                self.gpu.render_height.max(1) as f32,
                0.0,
                0.1,
            );
            pass.set_bind_group(0, &world.main_bind_group, &[]);
            pass.set_pipeline(&world.entity_pipeline);
            pass.set_vertex_buffer(0, hslice);
            pass.draw(0..hand_count, 0..1);
        }
    }

    pub(super) fn record_paperdoll_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        elapsed_secs: f32,
        aspect: f32,
        overlay: &UiOverlayData<'_>,
    ) {
        let Some(world) = self.world.as_ref() else {
            return;
        };
        // Pass 2.5: Real 3D Hardware-Rendered Inventory Paperdoll (Steve voxel model tracking mouse cursor)
        if overlay.screen == rc_ui::ScreenState::Inventory {
            if let Some((dx0, dy0, dx1, dy1)) =
                rc_ui::screens::paperdoll_rect_ndc(overlay.inventory, aspect)
            {
                let tw = self.gpu.config.width;
                let th = self.gpu.config.height;
                if tw == 0
                    || th == 0
                    || !dx0.is_finite()
                    || !dy0.is_finite()
                    || !dx1.is_finite()
                    || !dy1.is_finite()
                {
                    return;
                }
                let sw = tw as f32;
                let sh = th as f32;
                let sx = (((dx0 * 0.5 + 0.5) * sw).floor() as i64).clamp(0, (tw - 1) as i64) as u32;
                let sy = (((0.5 - dy1 * 0.5) * sh).floor() as i64).clamp(0, (th - 1) as i64) as u32;
                let sx1 = (((dx1 * 0.5 + 0.5) * sw).ceil() as i64).clamp((sx + 1) as i64, tw as i64)
                    as u32;
                let sy1 = (((0.5 - dy0 * 0.5) * sh).ceil() as i64).clamp((sy + 1) as i64, th as i64)
                    as u32;
                let sw_u = sx1 - sx;
                let sh_u = sy1 - sy;
                let vx = sx as f32;
                let vy = sy as f32;
                let vw = sw_u as f32;
                let vh = sh_u as f32;

                let dcx = (dx0 + dx1) * 0.5;
                let dcy = (dy0 + dy1) * 0.5;
                let rel_x = (overlay.cursor_ndc.0 - dcx).clamp(-1.0, 1.0);
                let rel_y = (overlay.cursor_ndc.1 - dcy).clamp(-1.0, 1.0);
                let body_yaw = (rel_x * 0.52).clamp(-0.42, 0.42);
                let head_yaw = (rel_x * 0.65).clamp(-0.58, 0.58);
                let head_pitch = (rel_y * 0.68).clamp(-0.50, 0.50);

                let doll_ent = EntityRenderInfo {
                    pos: [0.0, 0.0, 0.0],
                    yaw: body_yaw,
                    head_yaw,
                    head_pitch,
                    walk_phase: elapsed_secs * 1.4,
                    limb_swing_amount: 0.06,
                    entity_kind: rc_entity_meshes::EntityKind::Player,
                    hurt_flash: 0.0,
                    death_progress: 0.0,
                    swell: 0.0,
                    metadata_flags: 0,
                    equipment: {
                        let arm_ench = overlay.inventory.armor_loadout.has_armor_enchant();
                        let slots = &overlay.inventory.armor_loadout.slots;
                        let main_w = overlay
                            .inventory
                            .selected_item()
                            .map(|def| {
                                if def.id.contains("golden_sword") {
                                    2
                                } else if def.id.contains("sword") {
                                    1
                                } else if def.id.contains("crossbow") {
                                    4
                                } else if def.id.contains("bow") {
                                    3
                                } else if def.id.contains("trident") {
                                    5
                                } else if def.id.contains("golden_axe") {
                                    7
                                } else if def.id.contains("axe") || def.id.contains("pickaxe") {
                                    6
                                } else if def.id.contains("shovel") || def.id.contains("hoe") {
                                    8
                                } else {
                                    0
                                }
                            })
                            .unwrap_or(0);
                        let off_w = if overlay
                            .inventory
                            .selected_item()
                            .map(|d| d.id == "shield")
                            .unwrap_or(false)
                        {
                            1
                        } else {
                            0
                        };
                        [
                            main_w,
                            off_w,
                            slots[0].map(|t| t.equip_code(arm_ench)).unwrap_or(0),
                            slots[1].map(|t| t.equip_code(arm_ench)).unwrap_or(0),
                            slots[2].map(|t| t.equip_code(arm_ench)).unwrap_or(0),
                            slots[3].map(|t| t.equip_code(arm_ench)).unwrap_or(0),
                        ]
                    },
                    sky_light: 15,
                    block_light: 0,
                    ground_y: None,
                    shadow_radius: 0.0,
                    skin_seed: 0,
                    is_baby: false,
                    uuid: [0u8; 16],
                    custom_skin_slim: None,
                    has_cape: false,
                    speed_xz: 0.0,
                    vel_y: 0.0,
                    frame_rotation: 0,
                    frame_item_tile: 0,
                    frame_item_is_map: false,
                    frame_item_is_block: false,
                    frame_item_enchanted: false,
                    frame_item_tint: [1.0; 3],
                    painting_variant: None,
                    swing_progress: 0.0,
                    skin_layers_mask: overlay.video_settings.skin_layers_mask & 0x7F,
                    mob_data_byte: 0,
                    mob_bool_flag: false,
                    variant_id: 0,
                    health: None,
                    armor_dye_colors: std::array::from_fn(|i| {
                        overlay.inventory.armor_stacks[i]
                            .as_ref()
                            .and_then(|s| s.components.as_ref())
                            .and_then(|c| c.dyed_color)
                    }),
                };
                let doll_atlas = rc_entity_meshes::entity_meshes::EntityAtlasLookup {
                    rects: &world.entity_atlas_rects,
                    width: world.entity_atlas_width,
                    height: world.entity_atlas_height,
                };
                self.scratch.doll_verts.clear();
                rc_entity_meshes::entity_meshes::append_voxel_humanoid(
                    &mut self.scratch.doll_verts,
                    &doll_ent,
                    Some(&doll_atlas),
                );
                let doll_count = self.scratch.doll_vb.upload(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &self.scratch.doll_verts,
                );
                if let Some(dslice) = self.scratch.doll_vb.slice_for::<EntityVertex>(doll_count) {
                    let doll_aspect = (vw / vh).max(0.2);
                    // Vanilla Minecraft InventoryScreen uses orthographic projection (zero perspective head enlargement)
                    let half_h = 1.18_f32;
                    let half_w = half_h * doll_aspect;
                    let doll_proj =
                        Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, 0.1, 20.0);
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
                        light_view_proj_far: Mat4::IDENTITY.to_cols_array_2d(),
                        camera_pos: [0.0, 1.02, 3.25, 0.0],
                        sun_dir_time: [0.38, 0.72, 0.58, elapsed_secs],
                        render_meta: [
                            world.render_meta[0],
                            super::pack_render_meta_flags(
                                overlay.video_settings,
                                0,
                                world.atlas_mip_levels,
                                0,
                                false,
                            ),
                            world.render_meta[2],
                            world.render_meta[3],
                        ],
                        shader_params: [0.0, 0.0, 0.0, 1.0],
                        weather_params: [0.0; 4],
                        break_block: [0.0; 4],
                        biome_sky_color: [0.47, 0.65, 1.0, 1.0],
                        biome_fog_color: [0.75, 0.85, 1.0, 1.0],
                        biome_water_fog_color: [0.024, 0.175, 0.44, 24.0],
                        fog_cloud_params: [192.0, 192.0, 0.0, 900.0],
                    };
                    self.gpu.queue.write_buffer(
                        &world.paperdoll_uniform_buf,
                        0,
                        bytemuck::bytes_of(&doll_globals),
                    );

                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rustcraft-paperdoll-3d-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: color_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.gpu.paperdoll_depth_view,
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
                    pass.set_scissor_rect(sx, sy, sw_u, sh_u);
                    pass.set_bind_group(0, &world.paperdoll_bind_group, &[]);
                    pass.set_pipeline(&world.paperdoll_pipeline);
                    pass.set_vertex_buffer(0, dslice);
                    pass.draw(0..doll_count, 0..1);
                }
            }
        }
    }
}

/// Build 6-face slightly-inflated (`±0.004`) textured crack cubes for multiplayer
/// `BlockDestruction (0x06)` entries using the packed `destroy_stage_0..9.png` atlas tiles.
pub fn append_remote_block_crack_meshes<F>(
    out: &mut Vec<EntityVertex>,
    cracks: &[([i32; 3], u8)],
    destroy_stages: &[u32; 10],
    sample_light: &F,
) where
    F: Fn([f32; 3]) -> (u8, u8),
{
    const PAD: f32 = 0.004;
    const TINT: [f32; 3] = [0.24, 0.24, 0.24];
    const TEX_MODE_CRACK: u32 = 1 | 0x80; // base_mode=1 (atlas_tex) + translucent alpha

    for &([bx, by, bz], stage) in cracks {
        let tile = destroy_stages[(stage as usize).min(9)];
        if tile == 0 {
            continue;
        }
        let x0 = bx as f32 - PAD;
        let y0 = by as f32 - PAD;
        let z0 = bz as f32 - PAD;
        let x1 = bx as f32 + 1.0 + PAD;
        let y1 = by as f32 + 1.0 + PAD;
        let z1 = bz as f32 + 1.0 + PAD;
        let (sky, blk) = sample_light([bx as f32 + 0.5, by as f32 + 0.5, bz as f32 + 0.5]);

        let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
            ([0.0, 1.0, 0.0], [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]]),
            ([0.0, -1.0, 0.0], [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]]),
            ([0.0, 0.0, 1.0], [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]),
            ([0.0, 0.0, -1.0], [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]]),
            ([1.0, 0.0, 0.0], [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]]),
            ([-1.0, 0.0, 0.0], [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]]),
        ];
        const UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

        for (normal, quad) in faces {
            for idx in [0usize, 1, 2, 0, 2, 3] {
                let mut v = EntityVertex {
                    pos: quad[idx],
                    normal,
                    color: TINT,
                    uv: UVS[idx],
                    tex_mode: TEX_MODE_CRACK,
                    tex_id: tile,
                };
                v.apply_light_and_hurt(sky, blk, 0.0);
                out.push(v);
            }
        }
    }
}

#[cfg(test)]
mod v10_remote_crack_tests {
    use super::append_remote_block_crack_meshes;

    #[test]
    fn remote_block_cracks_emit_36_textured_atlas_vertices_per_block() {
        let mut verts = Vec::new();
        let stages = [100, 101, 102, 103, 104, 105, 106, 107, 108, 109];
        let cracks = [([10, 64, -3], 4u8), ([11, 64, -3], 99u8)];
        append_remote_block_crack_meshes(&mut verts, &cracks, &stages, &|_| (15, 0));
        assert_eq!(verts.len(), 72);
        assert_eq!(verts[0].tex_id, 104);
        assert_eq!(verts[0].tex_mode & 0x8F, 1 | 0x80);
        // Out-of-range stage clamps to destroy_stages[9]
        assert_eq!(verts[36].tex_id, 109);
    }
}
