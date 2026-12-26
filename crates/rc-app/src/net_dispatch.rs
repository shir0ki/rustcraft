//! Multiplayer network event pump & world/entity/HUD state synchronization for `App`.

mod entity;
mod inventory;
mod ui;
mod world;

use super::*;

/// W20: Push the enclosing section plus every adjacent face/edge/corner neighbor section
/// touched when block `(x, y, z)` lies on a section boundary (`0` or `15`), preventing
/// boundary AO/light seams, unculled faces, or broken fluid slopes across chunk borders.
fn push_dirty_sections_for_block(
    dirty: &mut Vec<SectionPos>,
    world: &World,
    x: i32,
    y: i32,
    z: i32,
) {
    let sx = x.div_euclid(16);
    let sy = y.div_euclid(16);
    let sz = z.div_euclid(16);
    let lx = x.rem_euclid(16);
    let ly = y.rem_euclid(16);
    let lz = z.rem_euclid(16);
    let dxs: &[i32] = if lx == 0 {
        &[-1, 0]
    } else if lx == 15 {
        &[0, 1]
    } else {
        &[0]
    };
    let dys: &[i32] = if ly == 0 {
        &[-1, 0]
    } else if ly == 15 {
        &[0, 1]
    } else {
        &[0]
    };
    let dzs: &[i32] = if lz == 0 {
        &[-1, 0]
    } else if lz == 15 {
        &[0, 1]
    } else {
        &[0]
    };
    for &dx in dxs {
        for &dy in dys {
            for &dz in dzs {
                let sp = SectionPos::new(sx + dx, sy + dy, sz + dz);
                if (dx == 0 && dy == 0 && dz == 0) || world.section(sp).is_some() {
                    dirty.push(sp);
                }
            }
        }
    }
}

/// N08 (v177): Maximum per-frame main-thread time budget (2.2 ms) for mounting bulk chunk & light packets.
const BULK_NET_BUDGET_US: u128 = 2200;

/// Isolated state_id tracker for player inventory (`window_id == 0`) so inventory updates
/// never clobber the active remote container's `state_id` while a remote container is open.
pub(crate) static PLAYER_INVENTORY_STATE_ID: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);

#[inline]
fn record_container_state_id(
    active_remote_window_id: Option<i32>,
    remote_window_state_id: &mut i32,
    window_id: i32,
    state_id: i32,
) {
    if window_id == 0 {
        PLAYER_INVENTORY_STATE_ID.store(state_id, std::sync::atomic::Ordering::Release);
        if active_remote_window_id.is_none() || active_remote_window_id == Some(0) {
            *remote_window_state_id = state_id;
        }
    } else if active_remote_window_id == Some(window_id) {
        *remote_window_state_id = state_id;
    }
}

#[inline]
fn bulk_event_chunk_col(ev: &NetEvent) -> Option<(i32, i32)> {
    match ev {
        NetEvent::ChunkLoaded(c) => Some((c.chunk_x, c.chunk_z)),
        NetEvent::World(WorldEvent::ChunkLightUpdate {
            chunk_x, chunk_z, ..
        }) => Some((*chunk_x, *chunk_z)),
        _ => None,
    }
}

#[inline]
fn bulk_event_dist_sq(ev: &NetEvent, pcx: i32, pcz: i32) -> i64 {
    let (cx, cz) = bulk_event_chunk_col(ev).unwrap_or((pcx, pcz));
    let dx = (cx - pcx) as i64;
    let dz = (cz - pcz) as i64;
    dx * dx + dz * dz
}

/// Normalize a dynamically resolved `minecraft:mob_effect` name to its canonical short key.
#[inline]
fn resolve_mob_effect_key(resolved: Option<&str>) -> &str {
    resolved
        .map(|name| name.strip_prefix("minecraft:").unwrap_or(name))
        .unwrap_or("")
}

impl App {
    /// F34: Cancel all queued, in-flight, and completed async meshing jobs across the entire world.
    pub(crate) fn cancel_all_queued_mesh_tasks(&self) {
        const SENTINEL_COORD: i32 = i32::MAX / 2;
        self.async_mesher
            .cancel_outside(SENTINEL_COORD, SENTINEL_COORD, 0);
        let mut sentinel_col = std::collections::HashSet::with_capacity(1);
        sentinel_col.insert((SENTINEL_COORD, SENTINEL_COORD));
        self.async_mesher.cancel_columns(&sentinel_col);
    }

    /// F34: Synchronously reclaim a single unloaded chunk column across world storage, GPU VRAM,
    /// block entities, biome/crack caches, pending bulk packets, and queued async meshing tasks.
    fn unload_chunk_column_sync(
        &mut self,
        chunk_x: i32,
        chunk_z: i32,
        dirty_sections: &mut Vec<SectionPos>,
        server_lit_cols: &mut std::collections::HashSet<(i32, i32)>,
    ) {
        let mut cols = std::collections::HashSet::with_capacity(1);
        cols.insert((chunk_x, chunk_z));
        self.async_mesher.cancel_columns(&cols);
        self.pending_bulk_net
            .retain(|ev| bulk_event_chunk_col(ev) != Some((chunk_x, chunk_z)));
        dirty_sections.retain(|sp| sp.x != chunk_x || sp.z != chunk_z);
        server_lit_cols.remove(&(chunk_x, chunk_z));

        self.block_entities.unload_chunk(chunk_x, chunk_z);
        let _ = self.world.unload_chunk_column(chunk_x, chunk_z);
        self.mesh_cache
            .retain(|sp, _| sp.x != chunk_x || sp.z != chunk_z);
        self.section_biomes
            .retain(|sp, _| sp.x != chunk_x || sp.z != chunk_z);
        self.remote_block_cracks
            .retain(|pos, _| pos[0].div_euclid(16) != chunk_x || pos[2].div_euclid(16) != chunk_z);
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.remove_chunk_column(chunk_x, chunk_z);
        }
    }

    /// F34: Clear all transient world, VRAM, entity, block-entity, biome, particle, and queued
    /// meshing/network caches on dimension respawn, reconfiguration, server transfer, or disconnect.
    fn clear_transient_world_caches(
        &mut self,
        dirty_sections: &mut Vec<SectionPos>,
        server_lit_cols: &mut std::collections::HashSet<(i32, i32)>,
        clear_hud_state: bool,
    ) {
        dirty_sections.clear();
        server_lit_cols.clear();
        self.reset_transient_world_state(clear_hud_state);
    }

    pub(crate) fn pump_network(&mut self) {
        // Phase 1 (N08): Drain 100% of high-priority control packets every frame.
        let mut ctrl_events = Vec::new();
        let mut net_channel_closed = false;
        if let Some(net) = &self.net {
            loop {
                match net.try_recv_ctrl() {
                    Ok(ev) => ctrl_events.push(ev),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        net_channel_closed = true;
                        break;
                    }
                }
            }
            while self.pending_bulk_net.len() < 512 {
                match net.try_recv_bulk() {
                    Ok(ev) => self.pending_bulk_net.push(ev),
                    Err(_) => break,
                }
            }
        }
        if net_channel_closed && !ctrl_events.iter().any(|e| matches!(e, NetEvent::Error(_))) {
            ctrl_events.push(NetEvent::Error("网络连接通道已关闭".to_owned()));
        }
        if ctrl_events.is_empty() && self.pending_bulk_net.is_empty() {
            return;
        }

        let mut dirty_sections = Vec::new();
        let mut server_lit_cols: std::collections::HashSet<(i32, i32)> =
            std::collections::HashSet::new();
        for ev in ctrl_events {
            self.dispatch_net_event(ev, &mut dirty_sections, &mut server_lit_cols);
        }

        // Phase 2 (N08): Frame-budgeted (<= 2.2 ms) bulk chunk & light mounting, prioritized nearest-first.
        if !self.pending_bulk_net.is_empty() {
            let pcx = (self.player.pos.x.floor() as i32).div_euclid(16);
            let pcz = (self.player.pos.z.floor() as i32).div_euclid(16);
            if self.pending_bulk_net.len() > 1 {
                // Sort descending so `.pop()` yields the closest chunk/light update in O(1).
                self.pending_bulk_net.sort_unstable_by(|a, b| {
                    bulk_event_dist_sq(b, pcx, pcz).cmp(&bulk_event_dist_sq(a, pcx, pcz))
                });
            }
            let bulk_start = Instant::now();
            let mut processed = 0usize;
            while let Some(ev) = self.pending_bulk_net.pop() {
                self.dispatch_net_event(ev, &mut dirty_sections, &mut server_lit_cols);
                processed += 1;
                if processed >= 1 && bulk_start.elapsed().as_micros() >= BULK_NET_BUDGET_US {
                    break;
                }
            }
        }

        self.flush_dirty_sections(dirty_sections, &server_lit_cols);
    }

    fn dispatch_net_event(
        &mut self,
        ev: NetEvent,
        dirty_sections: &mut Vec<SectionPos>,
        server_lit_cols: &mut std::collections::HashSet<(i32, i32)>,
    ) {
        let _ = &mut *dirty_sections;
        let _ = &mut *server_lit_cols;
        match ev {
            NetEvent::Connected { protocol_version } => {
                self.net_protocol = Some(protocol_version);
                self.connecting_mp_name = None;
                self.connecting_mp_status.clear();
                if self.screen == ScreenState::ConnectingLocalServer {
                    self.set_screen(ScreenState::InGame);
                }
                self.sync_client_information_to_server();
                self.set_toast(format!("Connected (proto {protocol_version}) -> PLAY"));
                self.push_chat(format!("CONNECTED TO SERVER (PROTOCOL {protocol_version})"));
            }
            NetEvent::RegistrySynced(synced) => {
                for (k, v) in synced.registry_entries {
                    if k == "minecraft:item" || k == "item" {
                        self.inventory.sync_item_registry(
                            v.clone(),
                            Some(&self.item_model_atlas),
                            Some(&self.registry),
                        );
                    }
                    self.registry_store.register_registry_entries(k, v);
                }
                for (k, v) in synced.biomes {
                    self.registry_store.register_biome(k, v);
                }
                for (_, entry) in synced.biome_entries {
                    self.registry_store.register_biome_entry(entry);
                }
                for (_, entry) in synced.dimension_types {
                    self.registry_store.register_dimension_type(entry);
                }
                for entry in synced.enchantments {
                    self.registry_store.register_enchantment(entry);
                }
                for entry in synced.damage_types {
                    self.registry_store.register_damage_type(entry);
                }
                for entry in synced.painting_variants {
                    self.registry_store.register_painting_variant(entry);
                }
                for (tag, ids) in synced.block_tags {
                    self.registry_store
                        .register_tag(tag, ids.into_iter().collect());
                }
                for (k, v) in synced.cookies {
                    self.registry_store.store_cookie(k, v);
                }
                self.rebuild_biome_tint_palette();
                if !self.registry_store.biomes.is_empty()
                    || !self.registry_store.dimension_types.is_empty()
                {
                    log::info!(
                        "[reg]   synced {} biomes, {} dims, {} enchants, {} damage_types",
                        self.registry_store.biomes.len(),
                        self.registry_store.dimension_types.len(),
                        self.registry_store.enchantments.len(),
                        self.registry_store.damage_types.len()
                    );
                }
            }
            NetEvent::ChunkLoaded(chunk) => {
                let dim_key = match self.dimension {
                    Dimension::Overworld => "minecraft:overworld",
                    Dimension::Nether => "minecraft:the_nether",
                    Dimension::TheEnd => "minecraft:the_end",
                };
                let min_sec_y =
                    if let Some(dyn_dim) = self.registry_store.dimension_type_by_name(dim_key) {
                        dyn_dim.min_y.div_euclid(16)
                    } else if chunk.sections.len() <= 16 {
                        0
                    } else {
                        self.dimension.min_section_y()
                    };
                for (idx, sec) in chunk.sections.iter().enumerate() {
                    if let Some(bid) = sec.primary_biome {
                        self.section_biomes.insert(
                            SectionPos::new(chunk.chunk_x, min_sec_y + idx as i32, chunk.chunk_z),
                            bid,
                        );
                    }
                }
                let touched =
                    apply_chunk_to_world(&mut self.world, &self.registry, &chunk, min_sec_y);
                if let Some(ref light_data) = chunk.light {
                    let sky_secs = light_data.sky_sections(min_sec_y);
                    let block_secs = light_data.block_sections(min_sec_y);
                    for &(sy, data) in &sky_secs {
                        let sp = SectionPos::new(chunk.chunk_x, sy, chunk.chunk_z);
                        match data {
                            Some(rc_proto::light_packet::CompactNibbleArray::Uniform(lvl)) => {
                                self.world.apply_sky_light_uniform(sp, *lvl);
                            }
                            Some(rc_proto::light_packet::CompactNibbleArray::Dense(buf)) => {
                                self.world.apply_sky_light_section(sp, buf);
                            }
                            None => self.world.clear_sky_light_section(sp),
                        }
                    }
                    for &(sy, data) in &block_secs {
                        let sp = SectionPos::new(chunk.chunk_x, sy, chunk.chunk_z);
                        match data {
                            Some(rc_proto::light_packet::CompactNibbleArray::Uniform(lvl)) => {
                                self.world.apply_block_light_uniform(sp, *lvl);
                            }
                            Some(rc_proto::light_packet::CompactNibbleArray::Dense(buf)) => {
                                self.world.apply_block_light_section(sp, buf);
                            }
                            None => self.world.clear_block_light_section(sp),
                        }
                    }
                    server_lit_cols.insert((chunk.chunk_x, chunk.chunk_z));
                }
                // W31/W33/W34: Register dynamic block entities & NBT directly from `chunk.block_entities`
                // (O(K) instead of brute-force scanning 65,536 blocks per chunk on the main thread).
                for be in &chunk.block_entities {
                    let st = self.world.get_block(be.x, be.y, be.z);
                    if st != rc_world::blocks::AIR {
                        let props = self.registry.get(st);
                        let short = props
                            .name
                            .strip_prefix("minecraft:")
                            .unwrap_or(&props.name);
                        if rc_mesh::is_dynamic_block_entity_only_name(short)
                            || short == "enchanting_table"
                        {
                            self.block_entities
                                .sync_block_entity_from_props([be.x, be.y, be.z], props);
                        }
                    }
                    if let Some(sign_nbt) = &be.sign_text {
                        self.block_entities
                            .set_sign_nbt_text([be.x, be.y, be.z], sign_nbt);
                    }
                    if !be.banner_patterns.is_empty() {
                        self.block_entities
                            .set_banner_patterns([be.x, be.y, be.z], be.banner_patterns.clone());
                    }
                    if let Some(cmd_nbt) = &be.command_block {
                        let st = self.world.get_block(be.x, be.y, be.z);
                        let props = self.registry.get(st);
                        let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                        let mode = match short {
                            "chain_command_block" => 0,
                            "repeating_command_block" => 1,
                            _ => 2,
                        };
                        let conditional = props
                            .state_properties
                            .as_deref()
                            .is_some_and(|p| p.contains("conditional=true"));
                        self.block_entities.set_command_block_nbt(
                            [be.x, be.y, be.z],
                            cmd_nbt,
                            mode,
                            conditional,
                        );
                    }
                    if let Some(sb_nbt) = &be.structure_block {
                        self.block_entities
                            .set_structure_block_nbt([be.x, be.y, be.z], sb_nbt);
                    }
                }
                for &sp in &touched {
                    dirty_sections.push(sp);
                    // W20: Re-mesh adjacent loaded sections in the 8 surrounding columns so out-of-order
                    // chunk arrival never leaves unculled boundary faces, black AO seams, or cut-off water slopes.
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            if dx == 0 && dz == 0 {
                                continue;
                            }
                            let nsp = SectionPos::new(sp.x + dx, sp.y, sp.z + dz);
                            if self.world.section(nsp).is_some_and(|s| !s.is_empty()) {
                                dirty_sections.push(nsp);
                            }
                        }
                    }
                }
            }
            NetEvent::World(wev) => {
                if let Some(wev) = self.dispatch_world_event(wev, dirty_sections, server_lit_cols) {
                    if let Some(wev) = self.dispatch_entity_event(wev) {
                        if let Some(wev) = self.dispatch_inventory_event(wev) {
                            self.dispatch_ui_event(wev);
                        }
                    }
                }
            }
            NetEvent::Error(err) => {
                log::error!("[rc-net] connection error: {err}");
                self.set_toast(format!("连接中断: {err}"));
                self.push_chat(format!("NET ERROR: {err}"));
                self.connecting_mp_name = None;
                self.connecting_mp_status.clear();
                self.net = None;
                self.net_protocol = None;
                self.clear_session_data(false);
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.mp_hud.disconnect_reason = Some(err.clone());
                self.mp_hud.disconnect_spans = None;
                self.vanilla_modals.disconnected_reason = Some(err);
                self.vanilla_modals.disconnected_spans = None;
                self.vanilla_modals.resource_pack_prompt = None;
                if self.screen != ScreenState::MainMenu && self.screen != ScreenState::Multiplayer {
                    self.set_screen(ScreenState::Multiplayer);
                }
            }
        }
    }

    /// World, chunk, block, lighting, audio, particle, border & session-control events.
    /// Apply `SynchronizePlayerPosition` flags, track `AcceptTeleportation` acknowledgement,
    /// update RTT-adaptive smooth reconciliation, and follow up with authoritative `MovePlayerPosRot`.
    pub(crate) fn apply_synchronized_player_position(
        &mut self,
        corr: &rc_sim::reconciliation::ServerCorrection,
    ) {
        if let Some(ping_ms) = self.mp_hud.players.values().next().map(|p| p.ping_ms) {
            self.reconciliation.update_rtt_ms(f64::from(ping_ms.max(0)));
        }
        let outcome = self.reconciliation.apply_server_correction(
            corr,
            self.player.pos,
            self.player.vel,
            self.camera.yaw.to_degrees(),
            -self.camera.pitch.to_degrees(),
        );
        self.player.pos = outcome.resolved_pos;
        self.player.prev_pos = outcome.resolved_pos;
        self.player.vel = outcome.resolved_vel;
        self.fall_peak_y = outcome.resolved_pos.y;

        if let Some(ack) = self.reconciliation.take_pending_teleport_ack() {
            if let Some(net) = self.net.as_ref() {
                // `net_bridge` emits `AcceptTeleportation` (`ConfirmTeleportation`) immediately upon decode;
                // follow with the resolved absolute position/rotation so server & client stay locked under high RTT.
                net.send_move_look(
                    ack.x,
                    ack.y,
                    ack.z,
                    ack.yaw,
                    ack.pitch,
                    self.player.on_ground,
                    self.player.horizontal_collision,
                );
            }
            if outcome.triggered_rubberband || outcome.hard_snapped {
                log::warn!(
                    "[rc-net] SynchronizePlayerPosition ack id={} relatives=0x{:x} err_sq={:.4} rtt_ms={:.0} hard_snap={}",
                    ack.teleport_id,
                    corr.relatives,
                    outcome.error_dist_sq,
                    self.reconciliation.estimated_rtt_ms,
                    outcome.hard_snapped,
                );
            }
        }

        let smooth = self
            .reconciliation
            .smoothed_render_pos(outcome.resolved_pos);
        self.camera.pos = Vec3::new(
            smooth.x as f32,
            (smooth.y + self.player.eye_height) as f32,
            smooth.z as f32,
        );
        self.camera.yaw = outcome.resolved_yaw.to_radians();
        self.camera.pitch = (-outcome.resolved_pitch).to_radians().clamp(-1.54, 1.54);
        if outcome.hard_snapped {
            self.set_toast(format!(
                "Teleported ({:.1}, {:.1}, {:.1})",
                outcome.resolved_pos.x, outcome.resolved_pos.y, outcome.resolved_pos.z
            ));
        }
    }

    fn flush_dirty_sections(
        &mut self,
        mut dirty_sections: Vec<SectionPos>,
        server_lit_cols: &std::collections::HashSet<(i32, i32)>,
    ) {
        if !dirty_sections.is_empty() {
            dirty_sections.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            dirty_sections.dedup();
            // When connected to an authoritative Java/Bedrock server (including our local official
            // 26.4.1 Java sidecar), the server streams authoritative sky & block light sections in
            // `ChunkData` and `UpdateLight`. Never run full-world client lighting recomputation on
            // the main thread during network chunk streaming (which caused multi-second stalls).
            if self.net.is_none() {
                let has_sky = self.dimension == rc_world::dimension::Dimension::Overworld;
                let local_light_sections: Vec<SectionPos> = dirty_sections
                    .iter()
                    .copied()
                    .filter(|sp| !server_lit_cols.contains(&(sp.x, sp.z)))
                    .collect();
                if local_light_sections.len() > 24 && server_lit_cols.is_empty() {
                    self.world.recompute_light_with_sky(&self.registry, has_sky);
                } else if !local_light_sections.is_empty() {
                    let mut seen_cols: std::collections::HashSet<(i32, i32)> =
                        std::collections::HashSet::new();
                    for &sp in &local_light_sections {
                        if seen_cols.insert((sp.x, sp.z)) {
                            self.world.update_light_around_with_sky(
                                &self.registry,
                                sp.x * 16 + 8,
                                sp.y * 16 + 8,
                                sp.z * 16 + 8,
                                has_sky,
                            );
                        }
                    }
                }
            }
            let pcx = (self.player.pos.x.floor() as i32).div_euclid(16);
            let pcy = (self.player.pos.y.floor() as i32).div_euclid(16);
            let pcz = (self.player.pos.z.floor() as i32).div_euclid(16);
            self.async_mesher
                .set_player_focus(SectionPos::new(pcx, pcy, pcz));
            dirty_sections.sort_unstable_by_key(|sp| {
                let dx = (sp.x - pcx) as i64;
                let dy = (sp.y - pcy) as i64;
                let dz = (sp.z - pcz) as i64;
                dx * dx + dy * dy + dz * dz
            });
            let reg_arc = self.shared_registry();
            let urgent = dirty_sections.len() <= 4;
            for sp in dirty_sections {
                let window = std::sync::Arc::new(self.world.section_window(sp));
                if urgent {
                    self.async_mesher
                        .submit_urgent(sp, window, std::sync::Arc::clone(&reg_arc));
                } else {
                    self.async_mesher
                        .submit(sp, window, std::sync::Arc::clone(&reg_arc));
                }
            }
            // Reclaim far-away chunks, pending mesh jobs & GPU meshes beyond render distance (+2 buffer)
            let keep_radius = (self.settings.video.render_distance as i32).clamp(6, 32) + 2;
            self.async_mesher.cancel_outside(pcx, pcz, keep_radius);
            let unloaded = self.world.unload_chunks_outside(pcx, pcz, keep_radius);
            if !unloaded.is_empty() {
                let unloaded_set: std::collections::HashSet<(i32, i32)> =
                    unloaded.into_iter().collect();
                self.async_mesher.cancel_columns(&unloaded_set);
                self.pending_bulk_net.retain(|ev| {
                    !bulk_event_chunk_col(ev).is_some_and(|col| unloaded_set.contains(&col))
                });
                self.block_entities.unload_chunks(&unloaded_set);
                self.mesh_cache
                    .retain(|sp, _| !unloaded_set.contains(&(sp.x, sp.z)));
                self.section_biomes
                    .retain(|sp, _| !unloaded_set.contains(&(sp.x, sp.z)));
                self.remote_block_cracks.retain(|pos, _| {
                    !unloaded_set.contains(&(pos[0].div_euclid(16), pos[2].div_euclid(16)))
                });
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.remove_chunk_columns(&unloaded_set);
                }
            }
        }
    }
}

#[cfg(test)]
mod state_id_tests {
    use super::*;

    #[test]
    fn player_inventory_state_id_does_not_overwrite_open_remote_container() {
        let mut remote_state_id = 0;
        let open_remote = Some(5);

        // Remote container receives state_id = 42.
        record_container_state_id(open_remote, &mut remote_state_id, 5, 42);
        assert_eq!(remote_state_id, 42);

        // Player inventory (window_id == 0) update arrives while container 5 is open.
        record_container_state_id(open_remote, &mut remote_state_id, 0, 99);
        assert_eq!(remote_state_id, 42);
        assert_eq!(
            PLAYER_INVENTORY_STATE_ID.load(std::sync::atomic::Ordering::Acquire),
            99
        );

        // Unrelated remote container update (window_id == 3) is ignored.
        record_container_state_id(open_remote, &mut remote_state_id, 3, 7);
        assert_eq!(remote_state_id, 42);

        // After closing remote container, window_id == 0 updates mirror cleanly.
        record_container_state_id(None, &mut remote_state_id, 0, 105);
        assert_eq!(remote_state_id, 105);
    }
}
