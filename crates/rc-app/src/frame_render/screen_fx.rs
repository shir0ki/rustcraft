//! Per-frame screen-space overlays (portal, powder snow, spyglass, pumpkin, fire, darkness),
//! first-person arm / combat / ambience stepping, and network resource-cache event polling.

use crate::*;

impl App {
    pub(super) fn step_screen_filters_and_fx(&mut self, dt: f32) {
        self.totem_anim.step(dt);
        let pbx_f = self.player.pos.x.floor() as i32;
        let pby_f = self.player.pos.y.floor() as i32;
        let pbz_f = self.player.pos.z.floor() as i32;
        let feet_blk = self.world.get_block(pbx_f, pby_f, pbz_f);
        let head_blk_f =
            self.world
                .get_block(pbx_f, (self.player.pos.y + 1.4).floor() as i32, pbz_f);
        let in_portal = self.registry.get(feet_blk).name.contains("nether_portal")
            || self.registry.get(head_blk_f).name.contains("nether_portal");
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
    }

    pub(super) fn poll_net_cache_events(&mut self) {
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
    }
}
