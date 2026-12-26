//! Remote entity, dropped-item, item-frame, and third-person local player render snapshot assembly.
//!
//! Separated from `frame_render.rs` so entity visual attributes, painting/item-frame decoding,
//! and dynamic registry resolution stay cleanly isolated from GPU pass orchestration.

use crate::*;

impl App {
    pub(super) fn collect_remote_and_local_entities(
        &self,
        elapsed: f32,
        player_pos_f32: [f32; 3],
        active_hand_light: u8,
        drop_renders: &mut Vec<crate::drops::DroppedItemRender>,
        entity_infos: &mut Vec<EntityRenderInfo>,
    ) {
        entity_infos.extend(self.entities.iter().filter_map(|e| {
            // Route remote `minecraft:item` into the 3D dropped-item renderer via dynamic registry
            let dynamic_entity_name = self.registry_store.resolve_entity_type_name(e.entity_type);
            let is_dropped_item = dynamic_entity_name
                .is_some_and(|n| n.strip_prefix("minecraft:").unwrap_or(n) == "item");
            if is_dropped_item {
                let Some((raw_item_id, raw_cnt, enchanted)) = e.item_slot else {
                    return None;
                };
                if raw_cnt <= 0 {
                    return None;
                }
                let count = raw_cnt.clamp(1, 64) as u8;
                let bob = (elapsed * 3.2 + (e.id as f32) * 0.7).sin() * 0.08;
                let yaw = elapsed * 2.1 + (e.id as f32) * 1.1;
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
                let catalog_exact = !item_name.is_empty()
                    && self
                        .inventory
                        .catalog
                        .get(cat_idx)
                        .is_some_and(|d| d.id == item_name);
                if catalog_exact {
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
                } else if let Some(m) = self.item_model_atlas.block_models.get(item_name) {
                    let side_k = m.side.as_deref().or(m.top.as_deref());
                    if let Some(side_t) =
                        side_k.and_then(|k| self.item_model_atlas.tile_index.get(k).copied())
                    {
                        let top_t = m
                            .top
                            .as_deref()
                            .and_then(|k| self.item_model_atlas.tile_index.get(k).copied())
                            .unwrap_or(side_t);
                        let front_t = m
                            .front
                            .as_deref()
                            .and_then(|k| self.item_model_atlas.tile_index.get(k).copied())
                            .unwrap_or(side_t);
                        dr.has_block_faces = true;
                        dr.tile_idx = side_t;
                        dr.block_tiles = [top_t, top_t, side_t, front_t, front_t, side_t];
                        dr.height_ratio = m.height_ratio.clamp(0.125, 1.0);
                    }
                } else if let Some(&tile) = self
                    .item_model_atlas
                    .tile_index
                    .get(&format!("item/{item_name}"))
                {
                    dr.tile_idx = tile;
                    dr.is_extruded_item = true;
                } else if let Some(&tile) = self
                    .item_model_atlas
                    .tile_index
                    .get(&format!("block/{item_name}"))
                {
                    // Block textures (e.g. gravel, andesite, deepslate) render as 3D cubes, not flat 2D sprites.
                    dr.has_block_faces = true;
                    dr.tile_idx = tile;
                    dr.block_tiles = [tile; 6];
                    dr.height_ratio = 1.0;
                }
                drop_renders.push(dr);
                return None;
            }
            let resolved_entity_name = dynamic_entity_name.unwrap_or(e.entity_type_name.as_str());
            let entity_kind = rc_entity_meshes::EntityKind::from_name(resolved_entity_name);
            let p = [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32];
            let style = crate::entities::entity_visual_style(resolved_entity_name);
            let eye_h = (style.height * 0.85).clamp(0.35, 3.5);
            let (sky_light, block_light) = crate::entities::sample_entity_light(
                &self.world,
                p,
                eye_h,
                e.metadata_flags,
                player_pos_f32,
                active_hand_light,
            );
            let ground_y =
                crate::entities::find_entity_ground_y(&self.world, &self.registry, p, 6);
            let (
                frame_item_tile,
                frame_item_is_map,
                frame_item_is_block,
                frame_item_enchanted,
                frame_item_tint,
            ) = if dynamic_entity_name.is_some_and(|n| {
                let s = n.strip_prefix("minecraft:").unwrap_or(n);
                matches!(s, "item_frame" | "glow_item_frame")
            }) {
                if let Some((raw_id, cnt, ench)) = e.item_slot {
                    if cnt > 0 {
                        let (cat_idx, resolved_name) =
                            self.inventory.resolve_protocol_item_id(raw_id);
                        let item_name = resolved_name.as_deref().unwrap_or("");
                        let catalog_exact = self
                            .inventory
                            .catalog
                            .get(cat_idx)
                            .is_some_and(|d| item_name.is_empty() || d.id == item_name);
                        if catalog_exact {
                            if let Some(def) = self.inventory.catalog.get(cat_idx) {
                                let tile = self.inventory.tile_for_catalog(cat_idx);
                                let is_map = def.id == "filled_map";
                                let is_blk = self.inventory.block_icon_faces(cat_idx).is_some();
                                (tile, is_map, is_blk, ench, def.tint)
                            } else {
                                (0, false, false, ench, [1.0; 3])
                            }
                        } else if let Some(m) = self.item_model_atlas.block_models.get(item_name) {
                            let tile = m
                                .side
                                .as_deref()
                                .or(m.top.as_deref())
                                .and_then(|k| self.item_model_atlas.tile_index.get(k).copied())
                                .unwrap_or(0);
                            (tile, false, tile > 0, ench, [1.0; 3])
                        } else if let Some(&tile) = self
                            .item_model_atlas
                            .tile_index
                            .get(&format!("item/{item_name}"))
                            .or_else(|| {
                                self.item_model_atlas
                                    .tile_index
                                    .get(&format!("block/{item_name}"))
                            })
                        {
                            (tile, item_name == "filled_map", false, ench, [1.0; 3])
                        } else {
                            (0, item_name == "filled_map", false, ench, [1.0; 3])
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
                head_pitch: if dynamic_entity_name.is_some_and(|n| {
                    let s = n.strip_prefix("minecraft:").unwrap_or(n);
                    s == "minecart" || s.ends_with("_minecart")
                }) {
                    e.slope_pitch
                } else {
                    e.head_pitch
                },
                walk_phase: e.walk_phase,
                limb_swing_amount: e.anim_pose.limb_swing_amount,
                entity_kind,
                hurt_flash: e.hurt_flash,
                death_progress: e.death_progress(),
                swell: e.creeper_swell,
                metadata_flags: e.metadata_flags,
                equipment: e.equipment,
                sky_light,
                block_light,
                ground_y,
                shadow_radius: crate::entities::entity_shadow_radius(resolved_entity_name),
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
                painting_variant: e.painting_variant.map(|vid| {
                    self.registry_store
                        .painting_variant_by_network_id(vid)
                        .and_then(|entry| {
                            rc_entity_meshes::painting_catalog_index_by_name(&entry.asset_id)
                                .or_else(|| {
                                    rc_entity_meshes::painting_catalog_index_by_name(&entry.id)
                                })
                        })
                        .unwrap_or(vid)
                }),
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
                entity_kind: rc_entity_meshes::EntityKind::Player,
                hurt_flash: self.damage_flash,
                death_progress: if self.screen == ScreenState::Dead {
                    (self.death_anim_secs / 1.0).clamp(0.0, 1.0)
                } else {
                    0.0
                },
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
    }
}
