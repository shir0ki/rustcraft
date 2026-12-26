mod world_init;

use glam::{Mat4, Vec3};
use rc_mesh::SectionMesh;
use rc_world::SectionPos;

use rc_assets::VanillaAtlas;
use rc_gameplay::camera::Camera;

use super::entity_pass::EntityPassUploads;
use super::gpu_arena::{
    GpuArena, IndirectPageSpan, SlabAllocation, append_indirect_spans, append_indirect_spans_pairs,
};
use super::pipelines::voxel_buffer_layouts;
use super::post_pass::hash_shader_sources;
use super::types::{EntityVertex, GpuSectionEntry, LineVertex, UiOverlayData, WorldGpu};
use super::GpuRenderer;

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
}

/// Thread-safe snapshot of GPU handles & surface dimensions needed to compile
/// world shaders/pipelines and upload atlases on a background worker thread.
#[derive(Clone)]
pub struct GpuWorldInitContext {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) format: wgpu::TextureFormat,
    pub(super) render_width: u32,
    pub(super) render_height: u32,
    pub(super) surface_width: u32,
    pub(super) surface_height: u32,
    pub(super) depth_view: wgpu::TextureView,
    pub(super) hand_depth_view: wgpu::TextureView,
    pub(super) hud_shader: wgpu::ShaderModule,
}

/// Pre-compiled `WorldGpu` bundle produced on a background thread and installed
/// onto `GpuRenderer` in < 1 ms on the UI main thread.
pub struct PreparedWorldGpu {
    pub(super) world: WorldGpu,
    pub(super) built_surface_size: (u32, u32),
    pub(super) built_render_size: (u32, u32),
}

impl GpuRenderer {
    /// Capture a thread-safe clone of the GPU handles and current surface dimensions
    /// so `build_world_gpu_offthread` can compile shaders & upload atlases off the UI thread.
    pub fn world_init_context(&self) -> GpuWorldInitContext {
        GpuWorldInitContext {
            device: self.gpu.device.clone(),
            queue: self.gpu.queue.clone(),
            format: self.gpu.config.format,
            render_width: self.gpu.render_width,
            render_height: self.gpu.render_height,
            surface_width: self.gpu.config.width,
            surface_height: self.gpu.config.height,
            depth_view: self.gpu.depth_view.clone(),
            hand_depth_view: self.gpu.hand_depth_view.clone(),
            hud_shader: self.hud_shader.clone(),
        }
    }

    /// Install a `PreparedWorldGpu` built on a background thread in < 1 ms on the UI thread,
    /// automatically re-syncing size-dependent views if the window resized during loading.
    pub fn install_prepared_world(
        &mut self,
        prepared: PreparedWorldGpu,
        meshes: Vec<(SectionPos, SectionMesh)>,
    ) {
        let t0 = std::time::Instant::now();
        let built_surface = prepared.built_surface_size;
        let built_render = prepared.built_render_size;
        self.world = Some(prepared.world);
        let cur_surface = (self.gpu.config.width, self.gpu.config.height);
        let cur_render = (self.gpu.render_width, self.gpu.render_height);
        if cur_surface != built_surface || cur_render != built_render {
            log::info!(
                "[gpu-init] window resized during async init ({}x{} -> {}x{}), refreshing render targets",
                built_surface.0,
                built_surface.1,
                cur_surface.0,
                cur_surface.1
            );
            self.resize(cur_surface.0, cur_surface.1);
        }
        self.upload_meshes(meshes);
        log::info!(
            "[gpu-init] installed prepared WorldGpu on main thread in {:.1}ms",
            t0.elapsed().as_secs_f32() * 1000.0
        );
    }

    pub fn finish_world_init(
        &mut self,
        atlas: &VanillaAtlas,
        meshes: Vec<(SectionPos, SectionMesh)>,
        shader_pack: &dyn rc_shaders::ShaderPack,
        shader_option_values: &rc_data::shader_pack_meta::ShaderOptionValues,
    ) {
        let ctx = self.world_init_context();
        let world_wgsl = shader_pack.world_wgsl_with_options(shader_option_values);
        let post_wgsl = shader_pack.post_wgsl_with_options(shader_option_values);
        let extra_passes = shader_pack.extra_post_passes(shader_option_values);
        let shader_hash = hash_shader_sources(&world_wgsl, &post_wgsl, &extra_passes);
        let prepared = Self::build_world_gpu_offthread(
            &ctx,
            atlas,
            &world_wgsl,
            &post_wgsl,
            shader_hash,
        );
        self.install_prepared_world(prepared, meshes);
    }

    /// Build all 3D world textures, shaders, bind groups, and render pipelines on any thread.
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
