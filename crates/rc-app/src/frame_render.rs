//! Per-frame timing, camera/HUD/overlay snapshot assembly, and GPU render dispatch for `App`.

use super::*;
use std::cell::RefCell;

struct CachedNametag {
    raw_name: String,
    has_custom: bool,
    team_formatted: String,
    label: String,
    spans: Vec<rc_proto::text_component::StyledTextSpan>,
    last_frame: u64,
}

#[derive(Default)]
struct FrameRenderLocalCache {
    frame_seq: u64,
    chat_created: Vec<Instant>,
    nametags: HashMap<(i32, [u8; 16]), CachedNametag>,
    cached_shader_idx: usize,
    cached_shader_ver: u64,
    cached_shader_id: String,
    cached_shader_name: String,
    cached_shader_meta: rc_data::shader_pack_meta::ShaderPackMeta,
}

thread_local! {
    static FRAME_RENDER_CACHE: RefCell<FrameRenderLocalCache> =
        RefCell::new(FrameRenderLocalCache::default());
}

impl App {
    pub(crate) fn handle_redraw_requested(&mut self, _event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        let elapsed = (now - self.start_time).as_secs_f32();
        self.last_frame = now;

        if self.loading.is_some() {
            self.poll_loader(dt);
            if self.screen != ScreenState::AssetSetupWizard {
                if let (Some(ls), Some(renderer)) = (self.loading.as_ref(), self.renderer.as_mut())
                {
                    match renderer.render_loading(
                        ls.display_progress,
                        &ls.stage,
                        &ls.detail,
                        elapsed,
                    ) {
                        Ok(()) => {}
                        Err(e) => {
                            let sz = self.window.as_ref().map(|w| {
                                let s = w.inner_size();
                                (s.width, s.height)
                            });
                            if !renderer.handle_surface_error(e, sz) {
                                self.set_toast("显存不足 (GPU OutOfMemory)，已尝试降级恢复");
                            }
                        }
                    }
                    return;
                }
            }
        }

        let fade_overlay_alpha = if let Some(t0) = self.fade_out_start {
            let f = 1.0 - (t0.elapsed().as_secs_f32() / 0.30);
            if f <= 0.0 {
                self.fade_out_start = None;
                0.0
            } else {
                f
            }
        } else {
            0.0
        };

        // N07 (v176): Minimized power-saving path — keep 20Hz network heartbeat & physics tick, skip GPU/HUD submission.
        if self.window_minimized || self.renderer.as_ref().is_some_and(|r| r.is_minimized()) {
            self.poll_local_server();
            self.pump_network();
            self.step_simulation(dt, elapsed);
            if let Some(net) = &self.net {
                if now.duration_since(self.net_move_timer) >= Duration::from_millis(50) {
                    net.send_move_look(
                        self.player.pos.x,
                        self.player.pos.y,
                        self.player.pos.z,
                        self.camera.yaw.to_degrees(),
                        -self.camera.pitch.to_degrees(),
                        self.player.on_ground,
                        self.player.horizontal_collision,
                    );
                    self.net_move_timer = now;
                }
            }
            crate::settings::VideoSettings::pace_frame(now, 20);
            return;
        }

        let net_sim_t0 = Instant::now();
        self.poll_local_server();
        self.pump_network();
        self.step_simulation(dt, elapsed);
        let net_sim_ms = net_sim_t0.elapsed().as_secs_f32() * 1000.0;
        if self.hand_swing > 0.0 {
            self.hand_swing = (self.hand_swing - dt * 3.8).max(0.0);
        }
        if self.inventory.selected_slot != self.last_selected_slot {
            self.last_selected_slot = self.inventory.selected_slot;
            self.equip_progress = 0.0;
        }
        if self.equip_progress < 1.0 {
            self.equip_progress = (self.equip_progress + dt * 4.5).min(1.0);
        }
        // W55: Dynamic spring-damped compass, recovery compass, and clock needle animation
        let is_overworld = self.dimension == Dimension::Overworld;
        let compass_target = if is_overworld {
            let dx = self.world_spawn_pos[0] - self.player.pos.x as f32;
            let dz = self.world_spawn_pos[2] - self.player.pos.z as f32;
            let target_yaw = dz.atan2(dx) as f64;
            ((target_yaw - self.camera.yaw as f64) / std::f64::consts::TAU).rem_euclid(1.0)
        } else {
            (elapsed as f64 * 1.73 + (elapsed as f64 * 7.1).sin() * 0.45).rem_euclid(1.0)
        };
        let recovery_target = if is_overworld {
            // Spin slowly when no death location recorded in current session
            (elapsed as f64 * 0.42 + (elapsed as f64 * 2.9).sin() * 0.25).rem_euclid(1.0)
        } else {
            (elapsed as f64 * 2.31 + (elapsed as f64 * 9.7).cos() * 0.50).rem_euclid(1.0)
        };
        let clock_target = if is_overworld {
            (self.sun_angle as f64 / std::f64::consts::TAU).rem_euclid(1.0)
        } else {
            (elapsed as f64 * 1.91 + (elapsed as f64 * 8.3).sin() * 0.55).rem_euclid(1.0)
        };
        self.compass_wobble.update(compass_target, dt as f64);
        self.recovery_wobble.update(recovery_target, dt as f64);
        self.clock_wobble.update(clock_target, dt as f64);
        if let Some(renderer) = self.renderer.as_mut() {
            let c_frame = self.compass_wobble.frame_index(32);
            if self.last_compass_frame != Some(c_frame) {
                if let (Some(src_t), Some(dst_t)) = (
                    self.dynamic_item_tiles.compass_frames[c_frame],
                    self.dynamic_item_tiles.compass_base,
                ) {
                    if renderer.copy_atlas_tile_live(src_t, dst_t) {
                        self.last_compass_frame = Some(c_frame);
                    }
                }
            }
            let r_frame = self.recovery_wobble.frame_index(32);
            if self.last_recovery_frame != Some(r_frame) {
                if let (Some(src_t), Some(dst_t)) = (
                    self.dynamic_item_tiles.recovery_compass_frames[r_frame],
                    self.dynamic_item_tiles.recovery_compass_base,
                ) {
                    if renderer.copy_atlas_tile_live(src_t, dst_t) {
                        self.last_recovery_frame = Some(r_frame);
                    }
                }
            }
            let k_frame = self.clock_wobble.frame_index(64);
            if self.last_clock_frame != Some(k_frame) {
                if let (Some(src_t), Some(dst_t)) = (
                    self.dynamic_item_tiles.clock_frames[k_frame],
                    self.dynamic_item_tiles.clock_base,
                ) {
                    if renderer.copy_atlas_tile_live(src_t, dst_t) {
                        self.last_clock_frame = Some(k_frame);
                    }
                }
            }
        }

        if let Some(net) = &self.net {
            if now.duration_since(self.net_move_timer) >= Duration::from_millis(50) {
                net.send_move_look(
                    self.player.pos.x,
                    self.player.pos.y,
                    self.player.pos.z,
                    self.camera.yaw.to_degrees(),
                    -self.camera.pitch.to_degrees(),
                    self.player.on_ground,
                    self.player.horizontal_collision,
                );
                self.net_move_timer = now;
            }
        }

        let target: Option<([i32; 3], Vec<[f32; 6]>)> = if self.screen == ScreenState::InGame {
            self.current_target().and_then(|h| {
                let boxes =
                    crate::interaction::block_outline_boxes(&self.world, &self.registry, h.block);
                if boxes.is_empty() {
                    None
                } else {
                    Some((h.block, boxes))
                }
            })
        } else {
            None
        };
        // P2-F6-06: Interpolate local player render position with partial_tick for smooth 3rd-person rendering.
        let render_alpha = (self.tick_accum / 0.05).clamp(0.0, 1.0);
        let player_pos_f32 = [
            (self.player.prev_pos.x + (self.player.pos.x - self.player.prev_pos.x) * render_alpha) as f32,
            (self.player.prev_pos.y + (self.player.pos.y - self.player.prev_pos.y) * render_alpha) as f32,
            (self.player.prev_pos.z + (self.player.pos.z - self.player.prev_pos.z) * render_alpha) as f32,
        ];
        let held_light_for = |stack: Option<&crate::inventory::ItemStack>| -> u8 {
            stack
                .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                .map(|d| match d.id {
                    "lantern"
                    | "glowstone"
                    | "sea_lantern"
                    | "shroomlight"
                    | "jack_o_lantern"
                    | "lava_bucket"
                    | "beacon"
                    | "end_rod"
                    | "ochre_froglight"
                    | "verdant_froglight"
                    | "pearlescent_froglight"
                    | "copper_bulb" => 15,
                    "torch" | "wall_torch" | "campfire" | "copper_torch" => 14,
                    "blaze_rod" | "glow_berries" | "glow_ink_sac" => 11,
                    "soul_torch" | "soul_lantern" | "soul_campfire" | "crying_obsidian" => 10,
                    "redstone_torch" | "magma_block" => 7,
                    _ => 0,
                })
                .unwrap_or(0)
        };
        let active_hand_light: u8 =
            held_light_for(self.inventory.hotbar[self.inventory.selected_slot].as_ref())
                .max(held_light_for(self.inventory.offhand_stack.as_ref()));
        // N05 (v174): Reuse persistent FrameScratchBuffers across frames (zero steady-state Vec allocs).
        let mut drop_renders = std::mem::take(&mut self.frame_scratch.drop_renders);
        drop_renders.clear();
        drop_renders.extend(self.drops.render_snapshots_with_inventory(&self.inventory));
        let mut entity_infos = std::mem::take(&mut self.frame_scratch.entity_infos);
        entity_infos.clear();
        entity_infos.extend(self.entities.iter().filter_map(|e| {
            // W35: Route remote `minecraft:item` (entity_type 74) into the 3D dropped-item renderer
            if e.entity_type == 74 {
                let bob = (elapsed * 3.2 + (e.id as f32) * 0.7).sin() * 0.08;
                let yaw = elapsed * 2.1 + (e.id as f32) * 1.1;
                let (count, enchanted, raw_item_id) = match e.item_slot {
                    Some((id, cnt, ench)) => (cnt.clamp(1, 64) as u8, ench, id),
                    None => (1u8, false, 0i32),
                };
                let (cat_idx, resolved_item_name) =
                    self.inventory.resolve_protocol_item_id(raw_item_id);
                let item_name = resolved_item_name.as_deref().unwrap_or("");
                let mut dr = crate::drops::DroppedItemRender {
                    pos: glam::Vec3::new(
                        e.pos[0] as f32,
                        e.pos[1] as f32 + bob + 0.16,
                        e.pos[2] as f32,
                    ),
                    yaw,
                    color: [0.92, 0.86, 0.56],
                    count,
                    enchanted,
                    tile_idx: 0,
                    is_extruded_item: false,
                    has_block_faces: false,
                    block_tiles: [0; 6],
                    top_tint: [1.0; 3],
                    side_tint: [1.0; 3],
                    height_ratio: 1.0,
                    stack_seed: crate::drops::DroppedItemStore::seed_for_item(item_name, count)
                        ^ (e.id as u32),
                };
                if let Some(def) = self.inventory.catalog.get(cat_idx) {
                    let tile = self.inventory.tile_for_catalog(cat_idx);
                    dr.tile_idx = tile;
                    dr.color = def.hand_color;
                    if let Some(faces) = self.inventory.block_icon_faces(cat_idx) {
                        dr.has_block_faces = true;
                        dr.block_tiles = [
                            faces.top_tile,
                            faces.top_tile,
                            faces.right_tile,
                            faces.left_tile,
                            faces.left_tile,
                            faces.right_tile,
                        ];
                        dr.top_tint = faces.top_tint;
                        dr.side_tint = faces.side_tint;
                        dr.height_ratio = faces.height_ratio.clamp(0.125, 1.0);
                    } else if def.is_tool_shape || tile > 0 {
                        dr.is_extruded_item = true;
                        dr.top_tint = def.tint;
                        dr.side_tint = def.tint;
                    }
                }
                drop_renders.push(dr);
                return None;
            }
            let p = [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32];
            let eye_h = (crate::entities::entity_visual_style(e.entity_type).height * 0.85)
                .clamp(0.35, 3.5);
            let (sky_light, block_light) = crate::entities::sample_entity_light(
                &self.world,
                p,
                eye_h,
                e.metadata_flags,
                player_pos_f32,
                active_hand_light,
            );
            let ground_y = crate::entities::find_entity_ground_y(&self.world, &self.registry, p, 6);
            let (
                frame_item_tile,
                frame_item_is_map,
                frame_item_is_block,
                frame_item_enchanted,
                frame_item_tint,
            ) = if matches!(e.entity_type, 62 | 76) {
                if let Some((raw_id, cnt, ench)) = e.item_slot {
                    if cnt > 0 {
                        if let Some(def) = self.inventory.catalog.get(raw_id as usize) {
                            let tile = self.inventory.tile_for_catalog(raw_id as usize);
                            let is_map = def.id == "filled_map";
                            let is_blk = self.inventory.block_icon_faces(raw_id as usize).is_some();
                            (tile, is_map, is_blk, ench, def.tint)
                        } else {
                            (0, false, false, ench, [1.0; 3])
                        }
                    } else {
                        (0, false, false, false, [1.0; 3])
                    }
                } else {
                    (0, false, false, false, [1.0; 3])
                }
            } else {
                (0, false, false, false, [1.0; 3])
            };
            Some(EntityRenderInfo {
                pos: p,
                yaw: e.yaw,
                head_yaw: e.head_yaw,
                head_pitch: if matches!(e.entity_type, 88 | 25 | 57 | 67 | 138) {
                    e.slope_pitch
                } else {
                    e.head_pitch
                },
                walk_phase: e.walk_phase,
                limb_swing_amount: e.anim_pose.limb_swing_amount,
                entity_type: e.entity_type,
                hurt_flash: e.hurt_flash,
                death_progress: e.death_progress(),
                swell: e.creeper_swell,
                metadata_flags: e.metadata_flags,
                equipment: e.equipment,
                sky_light,
                block_light,
                ground_y,
                shadow_radius: crate::entities::entity_shadow_radius(e.entity_type),
                skin_seed: if e.uuid != [0u8; 16] {
                    u64::from_le_bytes(e.uuid[0..8].try_into().unwrap_or([0; 8]))
                        ^ u64::from_le_bytes(e.uuid[8..16].try_into().unwrap_or([0; 8]))
                } else {
                    (e.id as u64).wrapping_mul(0x9E3779B97F4A7C15)
                },
                is_baby: e.is_baby,
                uuid: e.uuid,
                custom_skin_slim: self.net_cache.skin_is_slim(&e.uuid),
                has_cape: self.net_cache.has_cape(&e.uuid),
                speed_xz: (e.vel[0] * e.vel[0] + e.vel[2] * e.vel[2]).sqrt() * 20.0,
                vel_y: e.vel[1] * 20.0,
                frame_rotation: e.item_frame_rotation,
                frame_item_tile,
                frame_item_is_map,
                frame_item_is_block,
                frame_item_enchanted,
                frame_item_tint,
                painting_variant: e.painting_variant,
                swing_progress: e.swing_timer,
                skin_layers_mask: e.skin_layers_mask,
                mob_data_byte: e.mob_data_byte,
                mob_bool_flag: e.mob_bool_flag,
                variant_id: e.variant_id,
                health: e.health,
                armor_dye_colors: [None; 4],
            })
        }));
        if self.camera.perspective != CameraPerspective::FirstPerson
            && self.screen != ScreenState::MainMenu
        {
            let speed_xz = (self.player.vel.x * self.player.vel.x
                + self.player.vel.z * self.player.vel.z)
                .sqrt() as f32;
            let arm_ench = self.inventory.armor_loadout.has_armor_enchant();
            let tier_id = |slot: Option<crate::armor::ArmorTier>| -> i32 {
                slot.map(|t| t.equip_code(arm_ench)).unwrap_or(0)
            };
            let arm = &self.inventory.armor_loadout.slots;
            let chest = if self.elytra_gliding {
                if arm_ench {
                    crate::armor::EQUIP_ELYTRA_CODE | crate::armor::ARMOR_ENCHANT_FLAG
                } else {
                    crate::armor::EQUIP_ELYTRA_CODE
                }
            } else {
                tier_id(arm[1])
            };
            let is_swimming = self.player.in_water && speed_xz > 0.12;
            let p_flags = (if self.player.in_lava { 0x01 } else { 0 })
                | (if self.player.sneaking { 0x02 } else { 0 })
                | (if is_swimming { 0x10 } else { 0 })
                | (if self.elytra_gliding { 0x80 } else { 0 });
            let (sky_light, block_light) = crate::entities::sample_entity_light(
                &self.world,
                player_pos_f32,
                1.62,
                p_flags,
                player_pos_f32,
                active_hand_light,
            );
            let ground_y = crate::entities::find_entity_ground_y(
                &self.world,
                &self.registry,
                player_pos_f32,
                6,
            );
            entity_infos.push(EntityRenderInfo {
                pos: player_pos_f32,
                yaw: -self.camera.yaw + std::f32::consts::FRAC_PI_2,
                head_yaw: 0.0,
                head_pitch: self.camera.pitch,
                walk_phase: elapsed * (4.0 + speed_xz * 1.4),
                limb_swing_amount: (speed_xz * 0.35).clamp(0.0, 1.0).max(self.hand_swing),
                entity_type: 161, // Official 26.4.1 minecraft:player
                hurt_flash: self.damage_flash,
                death_progress: 0.0,
                swell: 0.0,
                metadata_flags: p_flags,
                equipment: [
                    0,
                    0,
                    tier_id(arm[0]),
                    chest,
                    tier_id(arm[2]),
                    tier_id(arm[3]),
                ],
                sky_light,
                block_light,
                ground_y,
                shadow_radius: 0.50,
                skin_seed: {
                    let u = self.local_player_skin_uuid();
                    if u != [0u8; 16] {
                        u64::from_le_bytes(u[0..8].try_into().unwrap_or([0; 8]))
                            ^ u64::from_le_bytes(u[8..16].try_into().unwrap_or([0; 8]))
                    } else {
                        0
                    }
                },
                is_baby: false,
                uuid: self.local_player_skin_uuid(),
                custom_skin_slim: self.net_cache.skin_is_slim(&self.local_player_skin_uuid()),
                has_cape: self.net_cache.has_cape(&self.local_player_skin_uuid()),
                speed_xz,
                vel_y: self.player.vel.y as f32,
                frame_rotation: 0,
                frame_item_tile: 0,
                frame_item_is_map: false,
                frame_item_is_block: false,
                frame_item_enchanted: false,
                frame_item_tint: [1.0; 3],
                painting_variant: None,
                swing_progress: self.hand_swing,
                skin_layers_mask: self.settings.video.skin_layers_mask & 0x7F,
                mob_data_byte: 0,
                mob_bool_flag: false,
                variant_id: 0,
                health: Some(self.inventory.health),
                armor_dye_colors: std::array::from_fn(|i| {
                    self.inventory.armor_stacks[i]
                        .as_ref()
                        .and_then(|s| s.components.as_ref())
                        .and_then(|c| c.dyed_color)
                }),
            });
        }
        #[cfg(feature = "offline-sandbox")]
        for (mob_idx, mob) in self.mobs.mobs.iter().enumerate() {
            let p = mob.prev_pos.lerp(mob.pos, render_alpha as f32).to_array();
            let tid = mob.kind.render_type_id();
            let (sky_light, block_light) = crate::entities::sample_entity_light(
                &self.world,
                p,
                1.2,
                0,
                player_pos_f32,
                active_hand_light,
            );
            let ground_y = crate::entities::find_entity_ground_y(&self.world, &self.registry, p, 6);
            entity_infos.push(EntityRenderInfo {
                pos: p,
                yaw: mob.yaw,
                head_yaw: mob.head_yaw,
                head_pitch: mob.head_pitch,
                walk_phase: mob.walk_phase,
                limb_swing_amount: mob.limb_swing_amount,
                entity_type: tid,
                hurt_flash: mob.hurt_flash,
                death_progress: mob.death_progress(),
                swell: mob.swell,
                metadata_flags: 0,
                equipment: [0; 6],
                sky_light,
                block_light,
                ground_y,
                shadow_radius: crate::entities::entity_shadow_radius(tid),
                skin_seed: (mob_idx as u64)
                    .wrapping_add(1)
                    .wrapping_mul(0x9E3779B97F4A7C15),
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
                skin_layers_mask: 0x7F,
                mob_data_byte: 0,
                mob_bool_flag: false,
                variant_id: 0,
                health: None,
                armor_dye_colors: [None; 4],
            });
        }
        // W30: Sort entities back-to-front relative to camera so overlapping translucent shells
        // (Slime gel, Breeze wind rings, Charged Creeper electric arcs) blend in clean painter's order.
        let cam_pos = self.camera.pos;
        entity_infos.sort_unstable_by(|a, b| {
            let da = (a.pos[0] - cam_pos.x).powi(2)
                + (a.pos[1] - cam_pos.y).powi(2)
                + (a.pos[2] - cam_pos.z).powi(2);
            let db = (b.pos[0] - cam_pos.x).powi(2)
                + (b.pos[1] - cam_pos.y).powi(2)
                + (b.pos[2] - cam_pos.z).powi(2);
            db.total_cmp(&da)
        });
        let be_frustum = rc_mesh::frustum::FrustumPlanes::from_view_proj(
            self.camera.view_proj(16.0 / 9.0).to_cols_array_2d(),
        );
        let mut block_entity_infos = std::mem::take(&mut self.frame_scratch.block_entity_infos);
        block_entity_infos.clear();
        let pending_banners = self.block_entities.drain_pending_banner_composites();
        if !pending_banners.is_empty() {
            if let Some(r) = self.renderer.as_mut() {
                for spec in &pending_banners {
                    r.ensure_banner_and_shield_cached(spec);
                }
            }
        }
        block_entity_infos.extend(
            self.block_entities
                .render_infos_culled(cam_pos.to_array(), Some(&be_frustum)),
        );
        if let Some(r) = self.renderer.as_ref() {
            block_entity_infos.retain(|be| {
                if matches!(
                    be,
                    block_entities::BlockEntityRenderInfo::Beacon { active: true, .. }
                ) {
                    return true;
                }
                let bp = be.block_pos();
                let sp = SectionPos::new(
                    bp[0].div_euclid(16),
                    bp[1].div_euclid(16),
                    bp[2].div_euclid(16),
                );
                r.is_section_visible(sp)
            });
        }
        // drop_renders assembled above with local + remote `minecraft:item` entities.
        let mut arrow_renders = std::mem::take(&mut self.frame_scratch.arrow_renders);
        arrow_renders.clear();
        arrow_renders.extend(self.projectiles.render_snapshots());

        let mut chat_msgs = std::mem::take(&mut self.frame_scratch.chat_msgs);
        FRAME_RENDER_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            let mut idx = 0usize;
            for entry in &self.chat_history {
                let age = now.duration_since(entry.created).as_secs_f32();
                let alpha = if age < 8.0 {
                    0.95
                } else {
                    (1.0 - (age - 8.0) / 3.0).clamp(0.0, 0.95)
                };
                if idx < chat_msgs.len()
                    && idx < cache.chat_created.len()
                    && cache.chat_created[idx] == entry.created
                    && chat_msgs[idx].trust == entry.trust
                    && chat_msgs[idx].plain == entry.text
                    && chat_msgs[idx].spans.len() == entry.spans.len()
                {
                    chat_msgs[idx].alpha = alpha;
                } else if idx < chat_msgs.len() {
                    chat_msgs[idx].plain.clone_from(&entry.text);
                    chat_msgs[idx].spans.clone_from(&entry.spans);
                    chat_msgs[idx].alpha = alpha;
                    chat_msgs[idx].trust = entry.trust;
                    cache.chat_created[idx] = entry.created;
                } else {
                    chat_msgs.push(crate::ui::hud::ChatLineView {
                        plain: entry.text.clone(),
                        spans: entry.spans.clone(),
                        alpha,
                        trust: entry.trust,
                    });
                    cache.chat_created.push(entry.created);
                }
                idx += 1;
            }
            chat_msgs.truncate(idx);
            cache.chat_created.truncate(idx);
        });
        let mut debug_lines = std::mem::take(&mut self.frame_scratch.debug_lines);
        self.fill_debug_lines(&mut debug_lines);
        let label_age = now.duration_since(self.held_label_timer).as_secs_f32();
        let held_label_alpha = if label_age < 2.0 {
            0.98
        } else {
            (1.0 - (label_age - 2.0) / 1.0).clamp(0.0, 0.98)
        };
        let underwater = self.is_eye_underwater();
        // P2-F2-01: Vanilla Night Vision sine flicker during the final 10 seconds (200 ticks).
        let nv_rem = self.inventory.effect_remaining_secs(StatusEffectKind::NightVision);
        let night_vision: f32 = if nv_rem > 10.0 {
            1.0
        } else if nv_rem > 0.0 {
            let ticks = nv_rem * 20.0;
            (0.7 + 0.3 * (ticks * std::f32::consts::PI * 0.2).sin()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let eff_night_vision = night_vision;
        let empty_shader_vals = rc_data::shader_pack_meta::ShaderOptionValues::default();
        let shader_params = {
            let active_pack_id = self.shaders.active().id();
            let active_shader_values_owned =
                if self.settings.shader_options.contains_key(active_pack_id) {
                    None
                } else if active_pack_id.bytes().any(|b| b.is_ascii_uppercase()) {
                    Some(self.settings.shader_option_values(active_pack_id))
                } else {
                    None
                };
            let vals = self
                .settings
                .shader_options
                .get(active_pack_id)
                .or(active_shader_values_owned.as_ref())
                .unwrap_or(&empty_shader_vals);
            self.shaders.active().frame_params(
                eff_night_vision,
                self.underwater_blend,
                self.bloom_enabled,
                vals,
            )
        };
        let mut shader_packs_ui = std::mem::take(&mut self.frame_scratch.shader_packs_ui);
        let packs = self.shaders.packs();
        let active_idx = self.shaders.active_idx();
        let texts_match = shader_packs_ui.len() == packs.len()
            && packs.iter().enumerate().all(|(i, p)| {
                shader_packs_ui[i].0 == p.display_name() && shader_packs_ui[i].1 == p.description()
            });
        if texts_match {
            for (i, item) in shader_packs_ui.iter_mut().enumerate() {
                item.2 = i == active_idx;
            }
        } else {
            shader_packs_ui.clear();
            shader_packs_ui.extend(packs.iter().enumerate().map(|(i, p)| {
                (
                    p.display_name().to_owned(),
                    p.description().to_owned(),
                    i == active_idx,
                )
            }));
        }
        let (tw, th) = self
            .window
            .as_ref()
            .map(|win| {
                let sz = win.inner_size();
                (sz.width.max(1) as f32, sz.height.max(1) as f32)
            })
            .unwrap_or((1280.0, 720.0));
        let touch_hud_snap = self.touch.hud_snapshot(tw, th);
        let mut nametags = std::mem::take(&mut self.frame_scratch.nametags);
        nametags.clear();
        FRAME_RENDER_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.frame_seq = cache.frame_seq.wrapping_add(1);
            let frame_seq = cache.frame_seq;
            for e in self
                .entities
                .iter()
                .filter(|e| e.id != self.local_entity_id && e.entity_type == 161)
            {
                let sneaking = (e.metadata_flags & 0x02) != 0;
                let key = (e.id, e.uuid);
                let (label, spans) = if let Some(p) = self.mp_hud.players.get(&e.uuid) {
                    if p.has_custom_display && !p.display_spans.is_empty() {
                        let entry = cache.nametags.entry(key).or_insert_with(|| CachedNametag {
                            raw_name: String::new(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: String::new(),
                            spans: Vec::new(),
                            last_frame: frame_seq,
                        });
                        if !entry.has_custom
                            || entry.raw_name != p.name
                            || entry.spans != p.display_spans
                        {
                            entry.raw_name.clone_from(&p.name);
                            entry.has_custom = true;
                            entry.team_formatted.clear();
                            entry.label.clone_from(&p.name);
                            entry.spans.clone_from(&p.display_spans);
                        }
                        entry.last_frame = frame_seq;
                        (entry.label.clone(), entry.spans.clone())
                    } else {
                        let formatted = self.teams.format_name(&p.name);
                        let entry = cache.nametags.entry(key).or_insert_with(|| CachedNametag {
                            raw_name: String::new(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: String::new(),
                            spans: Vec::new(),
                            last_frame: frame_seq,
                        });
                        if entry.has_custom
                            || entry.raw_name != p.name
                            || entry.team_formatted != formatted
                        {
                            entry.raw_name.clone_from(&p.name);
                            entry.has_custom = false;
                            entry.spans = crate::i18n::flatten_text_or_component(&formatted, None);
                            entry.team_formatted = formatted;
                            entry.label.clone_from(&p.name);
                        }
                        entry.last_frame = frame_seq;
                        (entry.label.clone(), entry.spans.clone())
                    }
                } else {
                    let entry = cache.nametags.entry(key).or_insert_with(|| {
                        let fallback = format!("Player #{}", e.id);
                        let sp = crate::i18n::flatten_text_or_component(&fallback, None);
                        CachedNametag {
                            raw_name: fallback.clone(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: fallback,
                            spans: sp,
                            last_frame: frame_seq,
                        }
                    });
                    entry.last_frame = frame_seq;
                    (entry.label.clone(), entry.spans.clone())
                };
                // Fast DDA-step occlusion check from camera to entity head so sneaking players hide behind walls
                let target = glam::Vec3::new(
                    e.pos[0] as f32,
                    e.pos[1] as f32 + if sneaking { 1.45 } else { 1.75 },
                    e.pos[2] as f32,
                );
                let delta = target - self.camera.pos;
                let dist = delta.length();
                let mut occluded = false;
                if dist > 1.0 && dist < 96.0 {
                    let dir = delta / dist;
                    let steps = (dist * 2.0).ceil().min(128.0) as i32;
                    for s in 1..steps {
                        let sample = self.camera.pos + dir * (s as f32 * 0.5);
                        let b = self.world.get_block(
                            sample.x.floor() as i32,
                            sample.y.floor() as i32,
                            sample.z.floor() as i32,
                        );
                        if b != rc_data::blocks::AIR && self.registry.is_opaque(b) {
                            occluded = true;
                            break;
                        }
                    }
                }
                nametags.push(crate::ui::nametags::NametagEntry {
                    world_pos: [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                    label,
                    spans,
                    sneaking,
                    occluded,
                });
            }
            if frame_seq & 0x3F == 0 {
                cache.nametags.retain(|_, v| v.last_frame == frame_seq);
            }
        });
        self.camera.fov_effects_scale = if self.settings.video.fov_effects {
            self.settings.video.fov_effects_scale as f32 / 100.0
        } else {
            0.0
        };
        let cam_head_underwater = self.is_eye_underwater();
        self.camera.step_cinematic(dt);
        self.camera.step_visual_effects_ext(
            dt,
            self.was_sprinting && self.settings.video.fov_effects,
            self.fly_mode && self.settings.video.fov_effects,
            if self.settings.video.fov_effects {
                self.speed_effect_amp
            } else {
                0
            },
            cam_head_underwater,
        );
        let horiz_spd = (self.player.vel.x * self.player.vel.x
            + self.player.vel.z * self.player.vel.z)
            .sqrt() as f32;
        let bob_active = self.screen_filters.view_bobbing_enabled
            && self.player.on_ground
            && !self.fly_mode
            && !self.player.in_water
            && self.camera.perspective == CameraPerspective::FirstPerson;
        self.camera
            .step_view_bob(self.walk_bob, horiz_spd, bob_active, dt);
        self.frame_graph.push_dt(dt);
        let frame_ms = (dt * 1000.0).clamp(0.1, 100.0);
        let mesh_share = 0.06 + (self.mesh_cache.len() as f32 * 0.0005).min(0.22);
        #[cfg(feature = "offline-sandbox")]
        let mob_cnt = self.mobs.mobs.len();
        #[cfg(not(feature = "offline-sandbox"))]
        let mob_cnt = 0usize;
        let sim_share = 0.08 + (mob_cnt as f32 * 0.004).min(0.18);
        let ui_share = if self.screen.is_modal() { 0.16 } else { 0.09 };
        let world_share = (1.0 - mesh_share - sim_share - ui_share).max(0.20);
        self.frame_graph.push_breakdown(
            frame_ms * world_share,
            frame_ms * mesh_share,
            frame_ms * sim_share,
            frame_ms * ui_share,
        );
        if let Some(ping_ms) = self
            .mp_hud
            .players
            .values()
            .next()
            .map(|p| p.ping_ms as f32)
        {
            self.frame_graph.push_ping(ping_ms);
        }
        self.world_border.step(dt);
        self.subtitles.step(dt);
        while let Some(ev) = self.auth_worker.try_recv() {
            match ev {
                crate::auth_worker::AuthEvent::Status(msg) => {
                    self.vanilla_modals.realms_status = msg;
                }
                crate::auth_worker::AuthEvent::DeviceCode {
                    verification_uri,
                    user_code,
                } => {
                    self.set_toast(format!("设备码: {user_code}"));
                    self.vanilla_modals.realms_device_code = Some((verification_uri, user_code));
                }
                crate::auth_worker::AuthEvent::LoggedIn(session) => {
                    self.active_username = session.username.clone();
                    self.vanilla_modals
                        .set_microsoft_profile(session.username.clone(), session.uuid.clone());
                    self.vanilla_modals.realms_session = session;
                    self.vanilla_modals.realms_device_code = None;
                    self.vanilla_modals.realms_auth_step = None;
                    self.set_toast(format!("Microsoft 正版登录成功: {}", self.active_username));
                }
                crate::auth_worker::AuthEvent::AccountsUpdated {
                    accounts,
                    active_uuid,
                } => {
                    self.vanilla_modals.saved_accounts = accounts;
                    self.vanilla_modals.active_account_uuid = active_uuid;
                }
                crate::auth_worker::AuthEvent::ReauthRequired(msg) => {
                    self.vanilla_modals.realms_status = msg.clone();
                    self.set_toast(msg);
                }
                #[cfg(feature = "realms")]
                crate::auth_worker::AuthEvent::RealmsListed(list) => {
                    self.vanilla_modals.realms_list = list;
                    self.vanilla_modals.realms_auth_step = None;
                }
                #[cfg(feature = "realms")]
                crate::auth_worker::AuthEvent::RealmJoinReady(endpoint) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.clear_session_data(true);
                    self.net = Some(NetBridge::spawn_with_session(
                        endpoint.host.clone(),
                        endpoint.port,
                        self.vanilla_modals.realms_session.username.clone(),
                        None,
                        rc_proto::ServerEdition::Java,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::InGame);
                    self.set_toast(format!("正在连接官方 Realm: {}", endpoint.name));
                }
                crate::auth_worker::AuthEvent::Error(err) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.vanilla_modals.realms_status = err.clone();
                    self.set_toast(err);
                }
            }
        }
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
        let mesh_upload_ms = mesh_upload_t0.elapsed().as_secs_f32() * 1000.0;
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
                        let reg_arc = std::sync::Arc::new(self.registry.clone());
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
        self.totem_anim.step(dt);
        let pbx_f = self.player.pos.x.floor() as i32;
        let pby_f = self.player.pos.y.floor() as i32;
        let pbz_f = self.player.pos.z.floor() as i32;
        let feet_blk = self.world.get_block(pbx_f, pby_f, pbz_f);
        let head_blk_f =
            self.world
                .get_block(pbx_f, (self.player.pos.y + 1.4).floor() as i32, pbz_f);
        let in_portal = feet_blk == rc_world::dimension::NETHER_PORTAL;
        // W58: Nether portal intensity ramps 0.0 -> 1.0 over 4.0s (distortion_effects scales UV warp only)
        if in_portal {
            self.screen_filters.portal_distortion =
                (self.screen_filters.portal_distortion + dt / 4.0).min(1.0);
        } else {
            self.screen_filters.portal_distortion =
                (self.screen_filters.portal_distortion - dt * 1.6).max(0.0);
        }
        let in_powder_snow = self.registry.get(feet_blk).name.contains("powder_snow")
            || self.registry.get(head_blk_f).name.contains("powder_snow");
        if in_powder_snow {
            self.screen_filters.powder_snow_freeze =
                (self.screen_filters.powder_snow_freeze + dt / 7.0).min(1.0);
        } else {
            self.screen_filters.powder_snow_freeze =
                (self.screen_filters.powder_snow_freeze - dt / 2.0).max(0.0);
        }
        // 1.17 Spyglass smooth zoom & scope overlay when holding C in-game (outside F3 debug chord)
        let spyglass_active = self.screen == ui::ScreenState::InGame
            && self.keys.contains(&winit::keyboard::KeyCode::KeyC)
            && !self.keys.contains(&winit::keyboard::KeyCode::F3);
        let target_spy = if spyglass_active { 1.0 } else { 0.0 };
        self.screen_filters.spyglass_zoom +=
            (target_spy - self.screen_filters.spyglass_zoom) * (dt * 12.0).clamp(0.0, 1.0);
        if self.screen_filters.spyglass_zoom < 0.002 {
            self.screen_filters.spyglass_zoom = 0.0;
        }
        self.camera.spyglass_zoom = self.screen_filters.spyglass_zoom;
        let is_fp = self.camera.perspective == CameraPerspective::FirstPerson;
        self.screen_filters.wearing_pumpkin = is_fp
            && self.inventory.armor_stacks[0]
                .as_ref()
                .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                .is_some_and(|d| d.id == "carved_pumpkin");
        let local_fire_flag = self
            .entities
            .iter()
            .find(|e| e.id == self.local_entity_id)
            .is_some_and(|e| (e.metadata_flags & 0x01) != 0);
        self.screen_filters.on_fire = is_fp
            && local_fire_flag
            && self.inventory.mode != crate::inventory::GameMode::Creative;
        let h_spd = (self.player.vel.x.hypot(self.player.vel.z)) as f32;
        self.fp_arm.step(dt, h_spd, self.player.on_ground);
        self.combat.edition = if self.edition_state.edition == rc_proto::ServerEdition::Java {
            rc_sim::vanilla_mechanics::CombatEdition::Java
        } else {
            rc_sim::vanilla_mechanics::CombatEdition::Bedrock
        };
        self.combat.attack_speed_hz = self.inventory.held_attack_speed_hz();
        self.combat
            .step(dt, self.player.sneaking, self.fp_arm.shield_blocking);
        #[cfg(feature = "bedrock-experimental")]
        {
            let paper_active =
                self.player.sneaking || self.elytra_gliding || self.player.in_water || h_spd > 0.22;
            self.bedrock_native.tick_paper_doll(
                dt,
                self.edition_state.edition,
                paper_active,
                h_spd,
            );
        }
        let (amb_sky, _) =
            self.world
                .get_light(pbx_f, (self.player.pos.y + 1.62).floor() as i32, pbz_f);
        if let Some(cue) = self
            .ambience
            .step(dt, self.dimension, amb_sky, self.player.in_water)
        {
            self.subtitles.push(
                cue,
                [
                    self.player.pos.x as f32,
                    self.player.pos.y as f32,
                    self.player.pos.z as f32,
                ],
            );
        }
        if self.blindness_timer > 0.0 {
            self.blindness_timer = (self.blindness_timer - dt).max(0.0);
        }
        if self.nausea_timer > 0.0 {
            self.nausea_timer = (self.nausea_timer - dt).max(0.0);
        }
        if self.darkness_timer > 0.0 {
            self.darkness_timer = (self.darkness_timer - dt).max(0.0);
            let t_now = self.start_time.elapsed().as_secs_f32();
            // Slow-period cosine pulse oscillating visibility between ~15 and ~6 blocks
            let cos_pulse = 0.5 - 0.5 * (t_now * 0.78).cos();
            let fade = (self.darkness_timer / 1.5).clamp(0.0, 1.0);
            self.screen_filters.darkness_pulse = (cos_pulse * fade).clamp(0.0, 1.0);
        } else if self.screen_filters.darkness_pulse > 0.0 {
            self.screen_filters.darkness_pulse =
                (self.screen_filters.darkness_pulse - dt * 1.5).max(0.0);
        }
        for cev in self.net_cache.poll() {
            match cev {
                net_cache::CacheEvent::ResourcePackReady {
                    uuid,
                    path,
                    sha1_ok,
                    from_cache,
                    ..
                } => {
                    if !sha1_ok {
                        self.push_chat(format!(
                            "[ResourcePack] SHA-1 校验失败，已删除损坏包: {}",
                            path.display()
                        ));
                        if let Some(net) = self.net.as_ref() {
                            net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                        }
                    } else {
                        if let Some(net) = self.net.as_ref() {
                            net.send_resource_pack_response(
                                uuid,
                                rc_proto::play_send::ResourcePackResponseStatus::Downloaded as i32,
                            );
                        }
                        if !assets::validate_server_pack_zip(&path) {
                            let _ = std::fs::remove_file(&path);
                            self.push_chat("[ResourcePack] 资源包 ZIP 校验失败，已清理".to_owned());
                            if let Some(net) = self.net.as_ref() {
                                net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                            }
                        } else {
                            let lang = self.i18n.lang_code.clone();
                            let _ = self.i18n.load_from_zip(&path, &lang);
                            let tag = if from_cache {
                                "命中本地缓存 0 秒载入"
                            } else {
                                "下载并校验通过"
                            };
                            self.push_chat(format!("[ResourcePack] {tag}: {}", path.display()));
                            self.spawn_async_atlas_reload(
                                Some(path),
                                Some(uuid),
                                if from_cache {
                                    "已从本地缓存应用服务端资源包".to_owned()
                                } else {
                                    "已应用服务端资源包".to_owned()
                                },
                            );
                        }
                    }
                }
                net_cache::CacheEvent::ResourcePackFailed { uuid, url, reason } => {
                    self.push_chat(format!("[ResourcePack] Download failed ({url}): {reason}"));
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                    }
                }
                net_cache::CacheEvent::SkinReady {
                    uuid,
                    rgba_64x64,
                    ..
                } => {
                    if let Some(r) = self.renderer.as_mut() {
                        let _ = r.upload_player_skin(uuid, &rgba_64x64);
                    }
                }
                net_cache::CacheEvent::CapeReady { uuid, rgba_64x32 } => {
                    if let Some(r) = self.renderer.as_mut() {
                        let _ = r.upload_player_cape(uuid, &rgba_64x32);
                    }
                }
            }
        }
        let now_crack = Instant::now();
        self.remote_block_cracks
            .retain(|_, (_, ts)| now_crack.duration_since(*ts).as_secs_f32() < 4.0);
        let mut crack_list = std::mem::take(&mut self.frame_scratch.crack_list);
        crack_list.clear();
        crack_list.extend(
            self.remote_block_cracks
                .iter()
                .map(|(&pos, &(st, _))| (pos, st)),
        );
        let mut hitbox_list = std::mem::take(&mut self.frame_scratch.hitbox_list);
        hitbox_list.clear();
        hitbox_list.extend(
            self.entities
                .iter()
                .filter(|e| (e.metadata_flags & 0x20) == 0) // Hide Invisible entities
                .map(|e| {
                    let st = entities::entity_visual_style(e.entity_type);
                    let (w, h) = entity_meshes::entity_hitbox_aabb(
                        e.entity_type,
                        e.metadata_flags,
                        st.width,
                        st.height,
                    );
                    (
                        [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                        w,
                        h,
                        e.yaw.to_radians(),
                    )
                }),
        );
        let head_block = self.world.get_block(
            self.camera.pos.x.floor() as i32,
            self.camera.pos.y.floor() as i32,
            self.camera.pos.z.floor() as i32,
        );
        let in_lava = self.player.in_lava
            || (self.dimension == Dimension::Nether && head_block == rc_data::blocks::WATER);
        let head_name = &self.registry.get(head_block).name;
        let in_powder_snow = rc_sim::vanilla_physics::is_powder_snow_block(head_name);
        if in_lava && self.inventory.apply_fire_damage(dt * 3.0) {
            self.damage_flash = self.damage_flash.max(0.32);
        }
        let (cam_sky, _) = self.world.get_light(
            self.camera.pos.x.floor() as i32,
            self.camera.pos.y.floor() as i32,
            self.camera.pos.z.floor() as i32,
        );
        let camera_sky_exposure = (cam_sky as f32 / 15.0).clamp(0.0, 1.0);
        let (biome_sky_col, biome_fog_col, biome_water_fog_col) =
            self.update_smoothed_atmosphere(dt);
        self.sync_os_ime();
        if let Some(stack) = &self.inventory.hotbar[self.inventory.selected_slot] {
            if let Some(c) = stack.components.as_ref().filter(|c| !c.banner_patterns.is_empty()) {
                let def = &self.inventory.catalog[stack.catalog_idx];
                if def.id.contains("shield") || def.name.to_ascii_lowercase().contains("shield") {
                    let layers: Vec<rc_proto::BannerPatternLayer> = c
                        .banner_patterns
                        .iter()
                        .map(|l| rc_proto::BannerPatternLayer {
                            pattern: l.pattern.clone(),
                            color: rc_proto::item_components::dye_color_name(l.color)
                                .to_ascii_lowercase()
                                .replace(' ', "_"),
                        })
                        .collect();
                    let _ = self
                        .block_entities
                        .register_shield_pattern_composite([1.0, 1.0, 1.0], &layers);
                }
            }
        }
        let held = self.held_item_info();
        let held_block_quads = held.block_state.and_then(|bs| {
            self.registry
                .compiled_models()
                .and_then(|t| t.select_quads(bs, 0, 0, 0))
        });
        let chat_input_display: std::borrow::Cow<'_, str> = if self.screen == ScreenState::Chat {
            if !self.ime_state.preedit.is_empty() {
                if self.ime_state.preedit_cursor.is_some() {
                    let pre = self.ime_state.format_preedit_with_cursor();
                    std::borrow::Cow::Owned(self.chat_editor.render_with_formatted_preedit(&pre))
                } else {
                    std::borrow::Cow::Owned(
                        self.chat_editor
                            .render_with_preedit(&self.ime_state.preedit),
                    )
                }
            } else {
                std::borrow::Cow::Borrowed(self.chat_input.as_str())
            }
        } else {
            std::borrow::Cow::Borrowed("")
        };
        let active_pack_id_owned = self.shaders.active().id().to_owned();
        let active_shader_values_owned = if self
            .settings
            .shader_options
            .contains_key(&active_pack_id_owned)
        {
            None
        } else if active_pack_id_owned.bytes().any(|b| b.is_ascii_uppercase()) {
            Some(self.settings.shader_option_values(&active_pack_id_owned))
        } else {
            None
        };
        let (shader_name_owned, active_shader_meta_owned) = FRAME_RENDER_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            let cur_idx = self.shaders.active_idx();
            let cur_ver = self.shaders.options_version();
            if cache.cached_shader_idx != cur_idx
                || cache.cached_shader_ver != cur_ver
                || cache.cached_shader_id != active_pack_id_owned
            {
                cache.cached_shader_idx = cur_idx;
                cache.cached_shader_ver = cur_ver;
                cache.cached_shader_id.clone_from(&active_pack_id_owned);
                cache
                    .cached_shader_name
                    .clone_from(&self.shaders.active().display_name().to_owned());
                cache
                    .cached_shader_meta
                    .clone_from(self.shaders.active().meta());
            }
            (
                cache.cached_shader_name.clone(),
                cache.cached_shader_meta.clone(),
            )
        });
        let active_shader_values = self
            .settings
            .shader_options
            .get(&active_pack_id_owned)
            .or(active_shader_values_owned.as_ref())
            .unwrap_or(&empty_shader_vals);
        let overlay = UiOverlayData {
            screen: self.screen,
            in_world_session: self.net.is_some()
                || !self.mesh_cache.is_empty()
                || self.nav_stack.contains(&ScreenState::PauseMenu),
            chat_messages: &chat_msgs,
            chat_open: self.screen == ScreenState::Chat,
            chat_input: &chat_input_display,
            debug_lines: &debug_lines,
            inventory: &self.inventory,
            held_label_alpha,
            damage_flash: self.damage_flash,
            underwater,
            camera_sky_exposure,
            shader_params: {
                let mut sp = shader_params;
                sp.world_params[3] *= self.settings.video.exposure_scale();
                if !self.settings.video.detail_underwater_fog {
                    sp.world_params[2] = 0.0;
                }
                sp
            },
            shader_name: &shader_name_owned,
            shader_packs: &shader_packs_ui,
            active_shader_meta: &active_shader_meta_owned,
            active_shader_values,
            shader_options_page: self.shader_options_page,
            upscaler_label: self.upscaler.label(),
            weather_kind: self.weather.kind,
            rain_strength: if self.settings.video.detail_rain_snow {
                self.weather.rain_strength
            } else {
                0.0
            },
            thunder_flash: self.weather.thunder_flash,
            moon_phase: self.day_count % 8,
            break_progress: self.break_progress(),
            break_block: self.mining_target,
            biome_sky_color: biome_sky_col,
            biome_fog_color: biome_fog_col,
            biome_water_fog_color: biome_water_fog_col,
            chest_slots: self.chests.active_slots(),
            music_enabled: self.audio.music_enabled,
            current_music_track: self.audio.active_music_track(),
            fov_deg: self.fov_deg,
            mouse_sens: self.mouse_sens,
            bloom_enabled: self.bloom_enabled,
            video_settings: &self.settings.video,
            audio_settings: &self.settings.audio,
            control_settings: &self.settings.controls,
            keybind_scroll: self.keybind_scroll,
            keybind_listening: self.keybind_listening,
            current_fps: self.last_fps,
            servers: &self.settings.servers,
            touch_hud: Some(&touch_hud_snap),
            ui_theme: self.ui_theme,
            player_xyz: [
                self.player.pos.x.floor() as i32,
                self.player.pos.y.floor() as i32,
                self.player.pos.z.floor() as i32,
            ],
            dimension_id: self.dimension.shader_id() as u32,
            hand_light_level: {
                let held_id = self.inventory.hotbar[self.inventory.selected_slot]
                    .as_ref()
                    .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                    .map(|d| d.id)
                    .unwrap_or("");
                match held_id {
                    "torch" | "wall_torch" | "campfire" => 14,
                    "lantern"
                    | "glowstone"
                    | "sea_lantern"
                    | "shroomlight"
                    | "jack_o_lantern"
                    | "lava_bucket"
                    | "beacon"
                    | "end_rod"
                    | "ochre_froglight"
                    | "verdant_froglight"
                    | "pearlescent_froglight"
                    | "copper_bulb" => 15,
                    "soul_torch" | "soul_lantern" | "soul_campfire" | "crying_obsidian" => 10,
                    "blaze_rod" | "glow_berries" | "glow_ink_sac" => 11,
                    "redstone_torch" | "magma_block" => 7,
                    _ => 0,
                }
            },
            hand_light_soul: self.inventory.hotbar[self.inventory.selected_slot]
                .as_ref()
                .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                .is_some_and(|d| {
                    matches!(
                        d.id,
                        "soul_torch" | "soul_lantern" | "soul_campfire" | "sea_lantern"
                    )
                }),
            mp_hud: &self.mp_hud,
            tab_held: self.settings.controls.is_action_pressed(13, &self.keys)
                || self.touch_tab_toggle,
            local_username: &self.active_username,
            server_label: self.net.as_ref().map(|n| n.target_label.as_str()),
            server_pinger: &self.server_pinger,
            edition_state: &self.edition_state,
            nametags: &nametags,
            hide_hud: self.hide_hud,
            offhand_slot: self.offhand_slot,
            chat_suggestions: &self.chat_suggestions,
            chat_suggestion_idx: self.chat_suggestion_idx,
            chat_scroll: self.chat_scroll,
            in_lava,
            in_powder_snow,
            debug_chunk_borders: self.debug_chunk_borders,
            debug_hitboxes: self.debug_hitboxes,
            remote_block_cracks: &crack_list,
            hitbox_entities: &hitbox_list,
            teams: &self.teams,
            world_border: &self.world_border,
            frame_graph: &self.frame_graph,
            frame_metrics: &self.frame_metrics,
            blindness_strength: (self.blindness_timer / 1.5).clamp(0.0, 1.0),
            nausea_strength: (self.nausea_timer / 1.5).clamp(0.0, 1.0),
            sleeping_fade: self.sleeping_fade,
            cursor_ndc: self.cursor_ndc,
            subtitles: &self.subtitles,
            #[cfg(feature = "bedrock-experimental")]
            recipe_book: &self.recipe_book,
            vanilla_modals: &self.vanilla_modals,
            resource_packs: &self.scanned_resource_packs,
            selected_resource_packs: &self.settings.selected_resource_packs,
            active_map_preview: self
                .map_store
                .active()
                .map(|m| (m.map_id, m.sample_grid(16))),
            #[cfg(feature = "bedrock-experimental")]
            bedrock_native: &self.bedrock_native,
            fp_arm: &self.fp_arm,
            totem_anim: &self.totem_anim,
            totem_tile_idx: self.ranged_tiles.totem_of_undying,
            player_sneaking: self.player.sneaking,
            player_gliding: self.elytra_gliding,
            screen_filters: &self.screen_filters,
            #[cfg(feature = "offline-sandbox")]
            local_worlds: &self.local_worlds,
            #[cfg(feature = "offline-sandbox")]
            selected_world_idx: self.selected_world_idx,
            #[cfg(feature = "offline-sandbox")]
            pending_delete_world: self.pending_delete_world.as_deref(),
            #[cfg(feature = "offline-sandbox")]
            create_world_draft: &self.create_world_draft,
            #[cfg(feature = "offline-sandbox")]
            create_world_seed_focused: self.create_world_seed_focused,
            connecting_world_name: {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.local_server
                        .as_ref()
                        .map(|s| s.world_name.as_str())
                        .or(self.connecting_mp_name.as_deref())
                        .unwrap_or(&self.create_world_draft.display_name)
                }
                #[cfg(not(feature = "offline-sandbox"))]
                {
                    self.connecting_mp_name
                        .as_deref()
                        .unwrap_or("Multiplayer Server")
                }
            },
            connecting_status: &{
                #[cfg(feature = "offline-sandbox")]
                {
                    self.local_server
                        .as_ref()
                        .map(|s| s.latest_status())
                        .unwrap_or_else(|| {
                            if !self.connecting_mp_status.is_empty() {
                                self.connecting_mp_status.clone()
                            } else {
                                "正在启动本地 Java 服务端...".to_owned()
                            }
                        })
                }
                #[cfg(not(feature = "offline-sandbox"))]
                {
                    if !self.connecting_mp_status.is_empty() {
                        self.connecting_mp_status.clone()
                    } else {
                        "正在连接服务器...".to_owned()
                    }
                }
            },
            language_search: &self.language_search,
            language_scroll: self.language_scroll,
            world_search: &self.world_search,
            world_scroll: self.world_scroll,
            selected_server_idx: self.selected_server_idx,
            server_form_name: &self.server_form_name,
            server_form_addr: &self.server_form_addr,
            server_form_addr_focused: self.server_form_addr_focused,
            force_unicode_font: self.force_unicode_font,
            debug_tools: &self.debug_tools,
            ime_preedit: &self.ime_state.preedit,
            attack_charge: self.combat.charge_fraction(),
            attack_target_in_range: {
                let fwd = self.camera.forward();
                let origin = [self.camera.pos.x, self.camera.pos.y, self.camera.pos.z];
                let dir = [fwd.x, fwd.y, fwd.z];
                self.entities
                    .raycast_entity(origin, dir, 3.2, Some(self.local_entity_id))
                    .is_some()
            },
            gamepad_connected: self.gamepad_connected,
            autosave_indicator_timer: self.autosave_indicator_timer,
            held_block_quads,
        };

        let icons = self.build_hotbar_icons();
        let render_cam = self.camera.render_camera(|bx, by, bz| {
            let bs = self.world.get_block(bx, by, bz);
            if !self.registry.is_solid(bs) {
                return false;
            }
            // W59: Skip non-collidable visually pass-through blocks (grass, flowers, water, cobwebs, vines, torches)
            let name = &self.registry.get(bs).name;
            !(name.contains("grass") && !name.contains("block")
                || name.contains("fern")
                || name.contains("flower")
                || name.contains("poppy")
                || name.contains("dandelion")
                || name.contains("tulip")
                || name.contains("orchid")
                || name.contains("cobweb")
                || name.contains("water")
                || name.contains("lava")
                || name.contains("vine")
                || name.contains("sapling")
                || name.contains("torch")
                || name.contains("lantern")
                || name.contains("sugar_cane"))
        });
        let use_modern_ui = crate::ui::modern_ui::is_modern_management_screen(self.screen);
        let mut modern_persist_needed = false;
        let mut pending_shader_action = crate::ui::modern_video::ShaderUiAction::None;
        let mut pending_asset_action = crate::ui::modern_video::AssetSourceUiAction::None;
        let mut pending_startup_action = crate::ui::modern_startup::StartupWizardAction::None;
        let mut pending_login_action = crate::ui::modern_startup::LoginCardAction::None;
        let mut modern_change_flags = crate::ui::modern_video::VideoChangeFlags::default();
        let mut close_modern_screen = false;
        if let Some(renderer) = self.renderer.as_mut() {
            if !renderer.is_world_ready() && !use_modern_ui {
                self.frame_scratch.entity_infos = entity_infos;
                self.frame_scratch.block_entity_infos = block_entity_infos;
                self.frame_scratch.drop_renders = drop_renders;
                self.frame_scratch.arrow_renders = arrow_renders;
                self.frame_scratch.chat_msgs = chat_msgs;
                self.frame_scratch.debug_lines = debug_lines;
                self.frame_scratch.shader_packs_ui = shader_packs_ui;
                self.frame_scratch.nametags = nametags;
                self.frame_scratch.crack_list = crack_list;
                self.frame_scratch.hitbox_list = hitbox_list;
                return;
            }
            let cam_block = [
                render_cam.pos.x.floor() as i32,
                render_cam.pos.y.floor() as i32,
                render_cam.pos.z.floor() as i32,
            ];
            if self.last_water_sort_block != Some(cam_block) {
                self.last_water_sort_block = Some(cam_block);
                renderer.resort_nearby_water_sections([
                    render_cam.pos.x,
                    render_cam.pos.y,
                    render_cam.pos.z,
                ]);
            }
            let precip_radius = compute_precipitation_radius(
                self.settings.video.weather_radius,
                self.settings.video.weather_quality,
            );
            let precip_enabled =
                self.settings.video.detail_rain_snow && self.dimension == Dimension::Overworld;
            let pby_w = self.player.pos.y.floor() as i32;
            let y_shift = crate::OVERWORLD_Y_SHIFT;
            let world_ref = &self.world;
            self.weather.rebuild_columns(
                render_cam.pos,
                precip_radius,
                precip_enabled,
                |wx, wz| rc_data::biomes::sample_biome(wx, wz, pby_w, 9 + y_shift),
                |wx, wz| {
                    let y_hi = (render_cam.pos.y.ceil() as i32 + 24).min(319);
                    let y_lo = (render_cam.pos.y.floor() as i32 - 24).max(-64);
                    for y in (y_lo..=y_hi).rev() {
                        if world_ref.get_block(wx, y, wz) != BlockStateId::AIR {
                            return (y + 1) as f32;
                        }
                    }
                    -64.0
                },
                |wx, wz, sy| {
                    let (sky, blk) = crate::entities::sample_entity_light(
                        world_ref,
                        [wx as f32 + 0.5, sy, wz as f32 + 0.5],
                        0.5,
                        0,
                        player_pos_f32,
                        active_hand_light,
                    );
                    let lvl = (sky.max(blk) as f32) / 15.0;
                    // Mojang lightmap curve x / (3 - 2x)
                    lvl / (3.0 - 2.0 * lvl)
                },
            );
            self.particles
                .set_quality_tier(self.settings.video.particles);
            let mut modern_video_copy = if use_modern_ui {
                Some(self.settings.video.clone())
            } else {
                None
            };
            let mut modern_video_outcome: Option<crate::ui::modern_video::ModernVideoOutcome> =
                None;
            let mut modern_startup_action = crate::ui::modern_startup::StartupWizardAction::None;
            let mut modern_login_action = crate::ui::modern_startup::LoginCardAction::None;
            let active_screen = self.screen;
            let modern_video_state = &mut self.modern_video_state;
            let modern_startup_state = &mut self.modern_startup_state;
            // Sync saved accounts snapshot into login card when showing login view
            if active_screen == ScreenState::AssetSetupWizard
                && modern_startup_state.show_login_card
            {
                modern_startup_state.login.saved_accounts =
                    self.vanilla_modals.saved_accounts.clone();
            }
            let shaders_mut = &mut self.shaders;
            let mut modern_ui_closure = |ctx: &egui::Context| match active_screen {
                ScreenState::AssetSetupWizard => {
                    let (wa, la) = crate::ui::modern_startup::show_startup_or_login_card(
                        ctx,
                        modern_startup_state,
                    );
                    modern_startup_action = wa;
                    modern_login_action = la;
                }
                ScreenState::VideoSettings | ScreenState::ShaderPacks => {
                    if let Some(vid) = modern_video_copy.as_mut() {
                        modern_video_outcome =
                            Some(crate::ui::modern_video::show_modern_video_and_shaders(
                                ctx,
                                modern_video_state,
                                vid,
                                shaders_mut,
                            ));
                    }
                }
                _ => {}
            };
            let modern_ui_arg: Option<(&Window, &mut dyn FnMut(&egui::Context))> = if use_modern_ui
            {
                self.window
                    .as_deref()
                    .map(|w| (w, &mut modern_ui_closure as &mut dyn FnMut(&egui::Context)))
            } else {
                None
            };
            let dim_id = match self.dimension {
                Dimension::Overworld => 0u8,
                Dimension::Nether => 1u8,
                Dimension::TheEnd => 2u8,
            };
            let persp_id = self.camera.perspective as u8;
            renderer.check_temporal_discontinuity(self.camera.pos.to_array(), dim_id, persp_id);
            let render_res = renderer.render(
                &render_cam,
                elapsed,
                self.sun_angle,
                target.as_ref().map(|(blk, boxes)| (*blk, boxes.as_slice())),
                &entity_infos,
                &block_entity_infos,
                &drop_renders,
                &arrow_renders,
                self.particles.slice_for_tier(self.settings.video.particles),
                &self.weather.columns,
                &self.weather.lightning_bolts,
                held,
                self.inventory.selected_slot,
                &icons,
                &overlay,
                fade_overlay_alpha,
                &self.fade_detail,
                &mut self.ui_hitboxes,
                &mut self.chat_span_hitboxes,
                |pos| {
                    crate::entities::sample_entity_light(
                        &self.world,
                        pos,
                        0.5,
                        0,
                        player_pos_f32,
                        active_hand_light,
                    )
                },
                modern_ui_arg,
            );
            drop(modern_ui_closure);
            let mut modern_vsync_update = None;
            if let Some(outcome) = modern_video_outcome {
                modern_change_flags = outcome.change_flags;
                if outcome.settings_changed {
                    if let Some(updated_vid) = modern_video_copy.take() {
                        if outcome.change_flags.vsync_changed {
                            modern_vsync_update = Some(updated_vid.vsync);
                        }
                        self.settings.video = updated_vid;
                        modern_persist_needed = true;
                    }
                }
                pending_shader_action = outcome.shader_action;
                pending_asset_action = outcome.asset_action;
                close_modern_screen = outcome.close_requested;
            }
            pending_startup_action = modern_startup_action;
            pending_login_action = modern_login_action;
            if let Some(vsync) = modern_vsync_update {
                renderer.set_vsync(vsync);
            }
            match render_res {
                Ok(()) => {
                    if let Some(ss_res) = renderer.take_screenshot_result() {
                        match ss_res {
                            Ok(fname) => {
                                if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                    self.push_chat(format!("Saved screenshot as {fname}"));
                                    self.edition_state.push_notice(
                                        crate::edition::NoticeKind::System,
                                        "Screenshot Saved",
                                        &fname,
                                    );
                                } else {
                                    self.edition_state.push_notice(
                                        crate::edition::NoticeKind::System,
                                        "Screenshot Saved",
                                        format!("Saved to screenshots/{fname}"),
                                    );
                                }
                            }
                            Err(err) => {
                                self.push_chat(format!("Screenshot failed: {err}"));
                            }
                        }
                    }
                }
                Err(e) => {
                    let sz = self.window.as_ref().map(|w| {
                        let s = w.inner_size();
                        (s.width, s.height)
                    });
                    if !renderer.handle_surface_error(e, sz) {
                        self.set_toast("显存不足 (GPU OutOfMemory)，已尝试降级恢复");
                    }
                }
            }
        }

        // Return persistent scratch buffers to App to retain heap capacities for next frame.
        self.frame_scratch.entity_infos = entity_infos;
        self.frame_scratch.block_entity_infos = block_entity_infos;
        self.frame_scratch.drop_renders = drop_renders;
        self.frame_scratch.arrow_renders = arrow_renders;
        self.frame_scratch.chat_msgs = chat_msgs;
        self.frame_scratch.debug_lines = debug_lines;
        self.frame_scratch.shader_packs_ui = shader_packs_ui;
        self.frame_scratch.nametags = nametags;
        self.frame_scratch.crack_list = crack_list;
        self.frame_scratch.hitbox_list = hitbox_list;

        if modern_persist_needed {
            self.persist_settings();
            if modern_change_flags.render_distance_changed {
                self.set_toast(format!(
                    "渲染距离已更新为 {} 区块",
                    self.settings.video.render_distance
                ));
            } else if modern_change_flags.gui_scale_changed {
                self.set_toast(format!(
                    "界面缩放已更新为 {}",
                    if self.settings.video.gui_scale == 0 {
                        "自动".to_owned()
                    } else {
                        self.settings.video.gui_scale.to_string()
                    }
                ));
            } else if modern_change_flags.mipmap_changed {
                self.set_toast(format!(
                    "Mipmap 级别已更新为 {}",
                    self.settings.video.mipmap_levels
                ));
            }
        }
        if pending_shader_action != crate::ui::modern_video::ShaderUiAction::None {
            self.handle_modern_shader_action(pending_shader_action);
        }
        if pending_asset_action != crate::ui::modern_video::AssetSourceUiAction::None {
            self.handle_modern_asset_source_action(pending_asset_action);
        }
        if pending_startup_action != crate::ui::modern_startup::StartupWizardAction::None {
            self.handle_modern_startup_action(pending_startup_action);
        }
        if pending_login_action != crate::ui::modern_startup::LoginCardAction::None {
            self.handle_modern_login_action(pending_login_action);
        }
        if close_modern_screen {
            self.pop_screen();
        }

        let gpu_submit_ms = self
            .renderer
            .as_ref()
            .map(|r| r.last_gpu_submit_ms)
            .unwrap_or(0.0);
        let total_frame_ms = now.elapsed().as_secs_f32() * 1000.0;
        let render_build_ms =
            (total_frame_ms - net_sim_ms - mesh_upload_ms - gpu_submit_ms).max(0.0);
        self.frame_metrics.push_frame(
            (dt * 1000.0).max(total_frame_ms),
            net_sim_ms,
            mesh_upload_ms,
            render_build_ms,
            gpu_submit_ms,
        );
        if let Some(r) = self.renderer.as_ref() {
            self.frame_metrics
                .update_snapshot(r.profiler_snapshot(self.async_mesher.pending_count()));
        }

        self.fps_frames += 1;
        if (now - self.fps_timer).as_secs_f32() >= 1.0 {
            let win_secs = (now - self.fps_timer).as_secs_f32().max(0.001);
            let fps = self.fps_frames as f32 / win_secs;
            self.last_fps = fps;
            if let Some(net) = &self.net {
                let (rx_tot, tx_tot) = net.packet_totals();
                self.net_rx_pps = (rx_tot.saturating_sub(self.net_pkt_prev.0) as f32) / win_secs;
                self.net_tx_pps = (tx_tot.saturating_sub(self.net_pkt_prev.1) as f32) / win_secs;
                self.net_pkt_prev = (rx_tot, tx_tot);
            } else {
                self.net_rx_pps = 0.0;
                self.net_tx_pps = 0.0;
            }
            if let Some(w) = self.window.as_ref() {
                let shader_tag = self.shaders.active().display_name();
                let mode = if self.inventory.mode == GameMode::Creative {
                    "CREATIVE"
                } else {
                    "SURVIVAL"
                };
                let item_name = self.inventory.selected_item_name();
                let toast = self
                    .status_toast
                    .as_ref()
                    .filter(|(_, exp)| *exp > now)
                    .map(|(m, _)| format!(" | {m}"))
                    .unwrap_or_default();
                w.set_title(&format!(
                    "RustCraft v0.7 [{shader_tag} | {mode}] — {fps:.0} FPS | [{item_name}] | E Inv | B Shaders{toast}"
                ));
            }
            self.fps_frames = 0;
            self.fps_timer = now;
        }

        if let Some(cap_fps) = self.settings.video.effective_fps_cap(self.window_focused) {
            crate::settings::VideoSettings::pace_frame(now, cap_fps);
        }
    }
}

/// Compute precipitation column radius from `weather_radius` (3..=10) and `weather_quality`
/// (`0 = Default`, `1 = Fast` capped at 5, `2 = Fancy` full radius).
#[inline]
pub(crate) fn compute_precipitation_radius(weather_radius: u8, weather_quality: u8) -> i32 {
    let base = weather_radius.clamp(3, 10) as i32;
    if weather_quality == 1 {
        base.min(5)
    } else {
        base
    }
}

#[cfg(test)]
mod v12_weather_radius_tests {
    use super::compute_precipitation_radius;

    #[test]
    fn weather_radius_and_quality_gating() {
        assert_eq!(compute_precipitation_radius(10, 0), 10);
        assert_eq!(compute_precipitation_radius(10, 2), 10);
        assert_eq!(compute_precipitation_radius(10, 1), 5);
        assert_eq!(compute_precipitation_radius(4, 1), 4);
        assert_eq!(compute_precipitation_radius(1, 2), 3);
        assert_eq!(compute_precipitation_radius(25, 2), 10);
    }
}
