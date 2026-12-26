//! Multiplayer network event pump & world/entity/HUD state synchronization for `App`.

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
                        self.inventory.item_registry_names = v.clone();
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
                // W31: Auto-register 3D animated chests (single/double/trapped/ender/copper) in loaded sections
                for &sp in &touched {
                    if let Some(sec) = self.world.section(sp) {
                        let base_x = sp.x * 16;
                        let base_y = sp.y * 16;
                        let base_z = sp.z * 16;
                        for ly in 0..16 {
                            for lz in 0..16 {
                                for lx in 0..16 {
                                    let st = sec.get(lx, ly, lz);
                                    if st == rc_world::blocks::AIR {
                                        continue;
                                    }
                                    let props = self.registry.get(st);
                                    let short = props
                                        .name
                                        .strip_prefix("minecraft:")
                                        .unwrap_or(&props.name);
                                    if rc_mesh::is_dynamic_block_entity_only_name(short)
                                        || short == "enchanting_table"
                                    {
                                        self.block_entities.sync_block_entity_from_props(
                                            [
                                                base_x + lx as i32,
                                                base_y + ly as i32,
                                                base_z + lz as i32,
                                            ],
                                            props,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                // W33/W34: Apply decoded ChunkData block entity NBT (signs + banner patterns)
                for be in &chunk.block_entities {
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

    fn dispatch_world_event(
        &mut self,
        wev: WorldEvent,
        dirty_sections: &mut Vec<SectionPos>,
        server_lit_cols: &mut std::collections::HashSet<(i32, i32)>,
    ) -> Option<WorldEvent> {
        match wev {
            WorldEvent::BlockChanged { x, y, z, state_id } => {
                let mapped = self.registry.map_protocol_state(state_id);
                self.block_predictions.confirm_server_block([x, y, z]);
                if self.mining_target == Some([x, y, z]) {
                    self.mining_target = None;
                    self.mining_elapsed = 0.0;
                    self.mining_duration = 0.0;
                }
                self.world.set_block(x, y, z, mapped);
                self.block_entities
                    .sync_block_entity_from_props([x, y, z], self.registry.get(mapped));
                push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
            }
            WorldEvent::MultiBlockChanged(changes) => {
                for (x, y, z, state_id) in changes {
                    let mapped = self.registry.map_protocol_state(state_id);
                    self.block_predictions.confirm_server_block([x, y, z]);
                    if self.mining_target == Some([x, y, z]) {
                        self.mining_target = None;
                        self.mining_elapsed = 0.0;
                        self.mining_duration = 0.0;
                    }
                    self.world.set_block(x, y, z, mapped);
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], self.registry.get(mapped));
                    push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
                }
            }
            WorldEvent::BlockChangedAck { sequence } => {
                for ([x, y, z], prev_state) in self.block_predictions.ack_up_to(sequence) {
                    self.world.set_block(x, y, z, prev_state);
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], self.registry.get(prev_state));
                    push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
                }
            }
            WorldEvent::Teleport {
                x,
                y,
                z,
                vx,
                vy,
                vz,
                yaw,
                pitch,
                relatives,
                teleport_id,
            } => {
                let corr = rc_sim::reconciliation::ServerCorrection {
                    teleport_id,
                    x,
                    y,
                    z,
                    vx,
                    vy,
                    vz,
                    yaw,
                    pitch,
                    relatives,
                };
                self.apply_synchronized_player_position(&corr);
            }
            WorldEvent::Disconnect { reason, component } => {
                let spans = crate::i18n::flatten_text_or_component(&reason, component.as_ref());
                let localized = rc_proto::text_component::spans_plain_text(&spans);
                let display_reason = if localized.is_empty() {
                    reason
                } else {
                    localized
                };
                self.net = None;
                self.net_protocol = None;
                self.clear_session_data(false);
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.mp_hud.disconnect_reason = Some(display_reason.clone());
                self.mp_hud.disconnect_spans = Some(spans.clone());
                self.vanilla_modals.disconnected_reason = Some(display_reason.clone());
                self.vanilla_modals.disconnected_spans = Some(spans.clone());
                self.vanilla_modals.resource_pack_prompt = None;
                self.screen = ScreenState::Multiplayer;
                self.set_cursor_grab(false);
                self.set_toast(format!("Disconnected: {display_reason}"));
                self.push_chat_styled(
                    format!("Disconnected: {display_reason}"),
                    spans,
                    rc_proto::ChatTrustKind::System,
                );
            }
            WorldEvent::TimeUpdate { time_of_day, .. } => {
                let ticks = (time_of_day.unsigned_abs() % 24000) as f32;
                self.sun_angle = (ticks / 24000.0) * std::f32::consts::TAU;
            }
            WorldEvent::GameEvent { event, value } => match event {
                1 => self.weather.set(WeatherKind::Clear),
                2 => self.weather.set(WeatherKind::Rain),
                7 => {
                    if value.is_finite() {
                        self.weather.rain_strength = value.clamp(0.0, 1.0);
                    }
                }
                8 => {
                    if value > 0.2 {
                        self.weather.set(WeatherKind::Thunder);
                    } else if self.weather.rain_strength > 0.2 {
                        self.weather.set(WeatherKind::Rain);
                    } else {
                        self.weather.set(WeatherKind::Clear);
                    }
                }
                0 => {
                    self.push_chat("Your home bed was missing or obstructed".to_owned());
                }
                3 => {
                    let gm = value.round() as i32;
                    self.inventory.mode = if gm == 1 || gm == 3 {
                        GameMode::Creative
                    } else {
                        GameMode::Survival
                    };
                    if gm == 3 {
                        self.fly_mode = true;
                        self.may_fly_server = true;
                    }
                }
                _ => {}
            },
            WorldEvent::Login { entity_id } => {
                self.local_entity_id = entity_id;
            }
            WorldEvent::ChunkUnload { chunk_x, chunk_z } => {
                self.unload_chunk_column_sync(chunk_x, chunk_z, dirty_sections, server_lit_cols);
            }
            WorldEvent::BlockDestruction {
                entity_id,
                x,
                y,
                z,
                stage,
            } => {
                self.mp_hud
                    .apply_block_destruction(entity_id, [x, y, z], stage);
                if stage >= 10 {
                    self.remote_block_cracks.remove(&[x, y, z]);
                } else {
                    self.remote_block_cracks
                        .insert([x, y, z], (stage, Instant::now()));
                }
            }
            WorldEvent::Explosion { x, y, z, knockback } => {
                self.gamepad.trigger_rumble(
                    crate::gamepad::RumblePreset::Explosion,
                    self.settings.controls.gamepad_rumble,
                );
                if let Some([kx, ky, kz]) = knockback {
                    // N17 (v186): Accumulate explosion / wind-charge knockback onto player velocity
                    self.player.vel.x += kx;
                    self.player.vel.y += ky;
                    self.player.vel.z += kz;
                }
                self.particles
                    .spawn_death_puff(Vec3::new(x as f32, y as f32, z as f32));
                self.audio.play(SoundEvent::Hurt);
            }
            WorldEvent::ResourcePackPush {
                uuid,
                url,
                hash,
                forced,
                prompt,
            } => {
                if !net_cache::NetAssetCache::is_valid_pack_url(&url) {
                    self.push_chat(format!("[ResourcePack] 已拦截非法资源包 URL: {url}"));
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                    }
                } else {
                    let tag = if forced { "必选" } else { "可选" };
                    self.vanilla_modals.resource_pack_prompt =
                        Some(ui::vanilla_modals::ResourcePackPromptState {
                            uuid,
                            url: url.clone(),
                            hash,
                            forced,
                            prompt,
                        });
                    self.set_cursor_grab(false);
                    self.set_toast(format!("服务器推送{tag}资源包，请确认"));
                }
            }
            WorldEvent::ResourcePackPop { uuid } => {
                if let Some(ref pending) = self.vanilla_modals.resource_pack_prompt {
                    if uuid.is_none() || uuid == Some(pending.uuid) {
                        self.vanilla_modals.resource_pack_prompt = None;
                    }
                }
                let had_pack = self.net_cache.active_server_pack.take().is_some();
                self.push_chat("[ResourcePack] Cleared server resource pack".to_owned());
                if had_pack {
                    let lang = self.i18n.lang_code.clone();
                    let _ = self.i18n.reload_vanilla_base(&self.assets_root, &lang);
                    self.spawn_async_atlas_reload(
                        None,
                        None,
                        "Restored Default Resource Pack".to_owned(),
                    );
                }
            }
            WorldEvent::PlayerAbilities { flags, .. } => {
                let may_fly = (flags & 0x04) != 0;
                let is_flying = (flags & 0x02) != 0;
                self.may_fly_server = may_fly;
                self.fly_mode = is_flying && may_fly;
            }
            WorldEvent::SoundEffect {
                sound_id,
                sound_name,
                fixed_range,
                category,
                x,
                y,
                z,
                volume,
                pitch,
                seed,
            } => {
                let pos = [x as f32, y as f32, z as f32];
                let cat = crate::audio::sound_category_from_proto(category);
                let event_id_owned: Option<String> = sound_name
                    .or_else(|| {
                        self.registry_store
                            .resolve_sound_event_name(sound_id)
                            .map(str::to_owned)
                    })
                    .or_else(|| {
                        self.audio
                            .sound_registry
                            .event_id_by_index(sound_id)
                            .map(str::to_owned)
                    });
                if let Some(ref eid) = event_id_owned {
                    let _ = self.audio.play_server_sound(
                        eid,
                        cat,
                        Some(pos),
                        None,
                        volume,
                        pitch,
                        seed as u64,
                        fixed_range,
                    );
                }
            }
            WorldEvent::SoundEntity {
                sound_id,
                sound_name,
                fixed_range,
                category,
                entity_id,
                volume,
                pitch,
                seed,
            } => {
                let pos = if entity_id == self.local_entity_id {
                    self.camera.pos.to_array()
                } else {
                    self.entities
                        .get(entity_id)
                        .map(|ent| [ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32])?
                };
                let cat = crate::audio::sound_category_from_proto(category);
                let event_id_owned: Option<String> = sound_name
                    .or_else(|| {
                        self.registry_store
                            .resolve_sound_event_name(sound_id)
                            .map(str::to_owned)
                    })
                    .or_else(|| {
                        self.audio
                            .sound_registry
                            .event_id_by_index(sound_id)
                            .map(str::to_owned)
                    });
                if let Some(ref eid) = event_id_owned {
                    let _ = self.audio.play_server_sound(
                        eid,
                        cat,
                        Some(pos),
                        Some(entity_id),
                        volume,
                        pitch,
                        seed as u64,
                        fixed_range,
                    );
                }
            }
            WorldEvent::StopSound {
                category,
                sound_name,
            } => {
                let cat = category.map(crate::audio::sound_category_from_proto);
                self.audio.stop_sounds(cat, sound_name.as_deref());
            }
            WorldEvent::LevelParticles {
                particle_id,
                x,
                y,
                z,
                ox,
                oy,
                oz,
                speed,
                count,
                extra,
            } => {
                let p = Vec3::new(x as f32, y as f32, z as f32);
                let off = Vec3::new(ox, oy, oz);
                let dynamic_pname = self
                    .registry_store
                    .resolve_particle_type_name(particle_id)
                    .map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
                let pname = dynamic_pname
                    .unwrap_or_else(|| crate::particles::particle_name_from_protocol_id(particle_id));
                let (color_override, scale_override) = match extra {
                    rc_proto::ParticleExtra::Dust { rgb, scale } => (Some(rgb), scale),
                    rc_proto::ParticleExtra::ColorRgba(rgba) => {
                        let r = ((rgba >> 16) & 0xFF) as f32 / 255.0;
                        let g = ((rgba >> 8) & 0xFF) as f32 / 255.0;
                        let b = (rgba & 0xFF) as f32 / 255.0;
                        (Some([r, g, b]), 1.0)
                    }
                    _ => (None, 1.0),
                };
                if let rc_proto::ParticleExtra::BlockState(raw_state) = extra {
                    let bp = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
                    let mapped = self.registry.map_protocol_state(raw_state.max(0) as u32);
                    let (tile_idx, tint) = self.particle_tile_and_tint(mapped, bp);
                    self.particles
                        .spawn_block_break_textured(bp, mapped, tile_idx, tint);
                } else {
                    let n = count.clamp(1, 12) as usize;
                    for _ in 0..n {
                        self.particles.spawn_named_particle(
                            pname,
                            p,
                            off,
                            speed,
                            color_override,
                            scale_override,
                        );
                    }
                }
            }
            WorldEvent::WorldBorderInit {
                x,
                z,
                old_diameter,
                new_diameter,
                speed_ms,
                warning_blocks,
            } => {
                self.world_border
                    .init(x, z, old_diameter, new_diameter, speed_ms, warning_blocks);
            }
            WorldEvent::WorldBorderCenter { x, z } => {
                self.world_border.set_center(x, z);
            }
            WorldEvent::WorldBorderSize { diameter } => {
                self.world_border.set_size(diameter);
            }
            WorldEvent::WorldBorderLerpSize {
                old_diameter,
                new_diameter,
                speed_ms,
            } => {
                self.world_border
                    .lerp_size(old_diameter, new_diameter, speed_ms);
            }
            WorldEvent::ChunkLightUpdate {
                chunk_x,
                chunk_z,
                light,
                ..
            } => {
                let dim_key = match self.dimension {
                    Dimension::Overworld => "minecraft:overworld",
                    Dimension::Nether => "minecraft:the_nether",
                    Dimension::TheEnd => "minecraft:the_end",
                };
                let min_sec_y = self
                    .registry_store
                    .dimension_type_by_name(dim_key)
                    .map(|d| d.min_y.div_euclid(16))
                    .unwrap_or_else(|| self.dimension.min_section_y());
                if let Some(light_data) = light {
                    let sky_secs = light_data.sky_sections(min_sec_y);
                    let block_secs = light_data.block_sections(min_sec_y);
                    for &(sy, data) in &sky_secs {
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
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
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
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
                    server_lit_cols.insert((chunk_x, chunk_z));
                    let mut touched_ys = std::collections::HashSet::new();
                    for &(sy, _) in &sky_secs {
                        touched_ys.insert(sy);
                    }
                    for &(sy, _) in &block_secs {
                        touched_ys.insert(sy);
                    }
                    for sy in touched_ys {
                        for (dx, dy, dz) in [
                            (0, 0, 0),
                            (-1, 0, 0),
                            (1, 0, 0),
                            (0, -1, 0),
                            (0, 1, 0),
                            (0, 0, -1),
                            (0, 0, 1),
                        ] {
                            let sp = rc_world::SectionPos::new(chunk_x + dx, sy + dy, chunk_z + dz);
                            if self.world.section(sp).is_some_and(|s| !s.is_empty()) {
                                dirty_sections.push(sp);
                            }
                        }
                    }
                } else {
                    for sy in -4..=20 {
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
                        if self.world.section(sp).is_some() {
                            dirty_sections.push(sp);
                        }
                    }
                }
            }
            WorldEvent::BedrockChunkPublisher { .. } => {}
            WorldEvent::CookieRequest { key } => {
                if let Some(net) = self.net.as_ref() {
                    let payload = self.registry_store.get_cookie(&key).map(|v| v.to_vec());
                    net.send_cookie_response(key, payload);
                }
            }
            WorldEvent::StoreCookie { key, payload } => {
                self.registry_store.store_cookie(key, payload);
            }
            WorldEvent::BlockEvent {
                x,
                y,
                z,
                action_id,
                action_param,
                ..
            } => {
                let st = self.world.get_block(x, y, z);
                let props = self.registry.get(st);
                let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                if short == "note_block" {
                    // N36 (v205): Note Block 16 instruments + 0..=24 semitone pitch formula
                    let inst = if action_id == 0 {
                        let below = self.world.get_block(x, y - 1, z);
                        let below_name = self.registry.get(below).name.as_ref();
                        crate::audio::note_block_instrument_from_block_below(below_name)
                    } else {
                        action_id
                    };
                    let note = action_param.clamp(0, 24);
                    self.audio.play_note_block([x, y, z], inst, note);
                    self.subtitles.push(
                        "Note Block plays",
                        [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                    );
                } else if short == "piston" || short == "sticky_piston" {
                    let dir = match action_param & 7 {
                        0 => [0, -1, 0],
                        1 => [0, 1, 0],
                        2 => [0, 0, -1],
                        3 => [0, 0, 1],
                        4 => [-1, 0, 0],
                        _ => [1, 0, 0],
                    };
                    let extending = action_id == 0;
                    let col = if short == "sticky_piston" {
                        [0.46, 0.66, 0.34]
                    } else {
                        [0.68, 0.56, 0.36]
                    };
                    self.block_entities
                        .trigger_piston_move([x, y, z], dir, extending, col);
                } else if action_id == 1 {
                    if short == "bell" {
                        self.block_entities
                            .sync_block_entity_from_props([x, y, z], props);
                        self.block_entities
                            .trigger_bell_ring([x, y, z], action_param);
                        self.subtitles
                            .push("Bell rings", [x as f32, y as f32, z as f32]);
                    } else {
                        if rc_mesh::is_chest_block_entity_name(short)
                            || rc_mesh::is_shulker_box_block_entity_name(short)
                        {
                            self.block_entities
                                .sync_block_entity_from_props([x, y, z], props);
                        }
                        self.block_entities
                            .set_container_open_count([x, y, z], action_param);
                        let sub = if rc_mesh::is_shulker_box_block_entity_name(short) {
                            if action_param > 0 {
                                "Shulker Box opens"
                            } else {
                                "Shulker Box closes"
                            }
                        } else if action_param > 0 {
                            "Chest opens"
                        } else {
                            "Chest closes"
                        };
                        self.subtitles.push(sub, [x as f32, y as f32, z as f32]);
                    }
                }
            }
            WorldEvent::StartConfiguration => {
                // N27/F34: Clear old world, VRAM, entities, HUD & container state while TCP stays open.
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.set_toast("正在动态重新配置服务器状态...");
            }
            WorldEvent::TransferServer { host, port } => {
                self.push_chat(format!("Transferring to {host}:{port} (Intent=3)..."));
                self.set_toast(format!("跨服跳转 -> {host}:{port}"));
                let cookies = self.registry_store.cookies.clone();
                let mojang_sess = self.active_mojang_session();
                self.clear_session_data(true);
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.net = Some(NetBridge::spawn_transfer(
                    host,
                    port,
                    self.active_username.clone(),
                    None,
                    self.edition_state.edition,
                    cookies,
                    mojang_sess,
                ));
            }
            WorldEvent::DimensionRespawn { dimension_name, .. } => {
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, false);
                self.dimension = Dimension::from_identifier(&dimension_name);
                self.set_toast(format!("Dimension -> {}", dimension_name));
            }
            WorldEvent::BlockEntityData {
                x,
                y,
                z,
                kind,
                sign_text,
                banner_patterns,
                campfire_items,
                spawner_entity,
                command_block,
                structure_block,
            } => {
                let st = self.world.get_block(x, y, z);
                let props = self.registry.get(st);
                let bname = props.name.as_ref();
                let short = bname.strip_prefix("minecraft:").unwrap_or(bname);
                if rc_mesh::is_dynamic_block_entity_only_name(short) || short == "enchanting_table"
                {
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], props);
                } else if bname.contains("banner") {
                    let color = if bname.contains("red") {
                        [0.78, 0.20, 0.18]
                    } else if bname.contains("blue") {
                        [0.22, 0.36, 0.78]
                    } else if bname.contains("yellow") {
                        [0.92, 0.78, 0.20]
                    } else if bname.contains("green") {
                        [0.24, 0.56, 0.22]
                    } else if bname.contains("black") {
                        [0.14, 0.14, 0.16]
                    } else {
                        [0.90, 0.88, 0.84]
                    };
                    self.block_entities.register_banner([x, y, z], 0.0, color);
                } else if kind == 1 || kind == 2 || bname.contains("chest") {
                    self.block_entities.register_chest([x, y, z], 0.0);
                }
                if let Some(nbt) = sign_text {
                    self.block_entities.set_sign_nbt_text([x, y, z], &nbt);
                    if self.vanilla_modals.sign_editor_open
                        && self.vanilla_modals.sign_pos == [x, y, z]
                        && self.vanilla_modals.sign_lines.iter().all(|l| l.is_empty())
                    {
                        self.vanilla_modals.sign_lines = if self.vanilla_modals.sign_is_front {
                            nbt.front_text.lines.clone()
                        } else {
                            nbt.back_text.lines.clone()
                        };
                    }
                }
                if !banner_patterns.is_empty() {
                    self.block_entities
                        .set_banner_patterns([x, y, z], banner_patterns);
                }
                if campfire_items.iter().any(|s| s.is_some()) {
                    self.block_entities
                        .set_campfire_items([x, y, z], campfire_items);
                }
                if let Some(ent_id) = spawner_entity {
                    let is_trial = short == "trial_spawner";
                    self.block_entities
                        .set_spawner_entity([x, y, z], ent_id, is_trial);
                }
                if let Some(cmd_nbt) = command_block {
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
                        [x, y, z],
                        &cmd_nbt,
                        mode,
                        conditional,
                    );
                    if self.vanilla_modals.cmd_block_open
                        && self.vanilla_modals.cmd_block_pos == [x, y, z]
                        && self.vanilla_modals.cmd_block_command.is_empty()
                    {
                        let data = self.block_entities.command_blocks.get(&[x, y, z]).cloned();
                        self.vanilla_modals
                            .open_command_block([x, y, z], mode, data.as_ref());
                    }
                }
                if let Some(sb_nbt) = structure_block {
                    self.block_entities
                        .set_structure_block_nbt([x, y, z], &sb_nbt);
                    if self.vanilla_modals.struct_block_open
                        && self.vanilla_modals.struct_block_pos == [x, y, z]
                    {
                        let data = self
                            .block_entities
                            .structure_blocks
                            .get(&[x, y, z])
                            .cloned();
                        self.vanilla_modals
                            .open_structure_block([x, y, z], data.as_ref());
                    }
                }
            }
            WorldEvent::LevelEvent {
                event,
                x,
                y,
                z,
                data,
            } => match event {
                1006 | 1012 => self.audio.play(SoundEvent::BreakWood),
                1010 => {
                    // N36 (v205): Jukebox play record (data > 0) or stop (data == 0)
                    if let Some(title) = self.audio.play_jukebox([x, y, z], data) {
                        self.mp_hud.set_action_bar(format!("正在播放：{}", title));
                        self.subtitles.push(
                            format!("Jukebox: {title}"),
                            [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                        );
                    } else {
                        self.audio.stop_jukebox([x, y, z]);
                    }
                }
                1011 => {
                    // N36 (v205): Jukebox stop record
                    self.audio.stop_jukebox([x, y, z]);
                }
                2001 => {
                    let b = self.world.get_block(x, y, z);
                    let (tid, tint) = self.particle_tile_and_tint(b, [x, y, z]);
                    self.particles
                        .spawn_block_break_textured([x, y, z], b, tid, tint);
                    let grp = crate::vanilla_sounds::BlockSoundGroup::from_block_name(
                        self.registry.get(b).name.as_ref(),
                    );
                    self.audio.play_block_sound(
                        grp,
                        crate::vanilla_sounds::BlockSoundKind::Break,
                        [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                    );
                }
                _ => {}
            },
            WorldEvent::KeepAlive { .. }
            | WorldEvent::Ping { .. }
            | WorldEvent::ChunkBatchFinished { .. } => {}
            other => return Some(other),
        }
        None
    }

    /// Entity lifecycle, motion, metadata, attributes, passengers & status effect events.
    fn dispatch_entity_event(&mut self, wev: WorldEvent) -> Option<WorldEvent> {
        match wev {
            WorldEvent::EntitySpawn {
                id,
                uuid,
                entity_type,
                x,
                y,
                z,
            } => {
                self.entities
                    .spawn_with_uuid(id, uuid, entity_type, x, y, z);
                if entity_type == 80 {
                    // W44: Server-spawned `minecraft:lightning_bolt` triggers 3D forked bolt + sky flash
                    self.weather
                        .spawn_lightning_bolt(Vec3::new(x as f32, y as f32, z as f32));
                }
            }
            WorldEvent::EntityMove { id, x, y, z } => {
                self.entities.move_to(id, x, y, z);
            }
            WorldEvent::EntityMoveDelta { id, dx, dy, dz } => {
                self.entities.move_delta(id, dx, dy, dz);
            }
            WorldEvent::EntityRemove { ids } => {
                self.entities.remove_many(&ids);
            }
            WorldEvent::HurtAnimation { id, yaw } => {
                self.entities.trigger_hurt(id);
                if id == self.local_entity_id {
                    self.damage_flash = 1.0;
                    self.gamepad.trigger_rumble(
                        crate::gamepad::RumblePreset::Damage,
                        self.settings.controls.gamepad_rumble,
                    );
                    let tilt_scale = self.settings.video.damage_tilt as f32 / 100.0;
                    self.camera.trigger_directional_hurt(yaw, tilt_scale);
                    self.hand_swing = self.hand_swing.max(0.28 * tilt_scale);
                    self.audio.play(SoundEvent::Hurt);
                }
            }
            WorldEvent::EntityAnimation { id, animation } => {
                self.entities.trigger_animation(id, animation);
            }
            WorldEvent::EntityVelocity { id, vx, vy, vz } => {
                if id == self.local_entity_id {
                    // N17 (v186): Direct server knockback / motion assignment (vx/8000, vy/8000, vz/8000 already scaled)
                    self.player.vel = SimVec3::new(vx as f64, vy as f64, vz as f64);
                } else {
                    self.entities.set_velocity(id, vx, vy, vz);
                }
            }
            WorldEvent::EntityAttributes { entity_id, entries } => {
                if entity_id == self.local_entity_id {
                    // N16 (v185): Sync authoritative movement/jump/gravity/step/sneak/water attributes
                    for entry in &entries {
                        let mods: Vec<(f64, u8)> = entry
                            .modifiers
                            .iter()
                            .map(|m| (m.amount, m.operation))
                            .collect();
                        let applied = self
                            .registry_store
                            .resolve_attribute_name(entry.attribute_id)
                            .is_some_and(|name| {
                                self.player.attributes.apply_network_attribute_by_name(
                                    name,
                                    entry.base_value,
                                    &mods,
                                )
                            });
                        if !applied {
                            self.player.attributes.apply_network_attribute(
                                entry.attribute_id,
                                entry.base_value,
                                &mods,
                            );
                        }
                    }
                }
            }
            WorldEvent::UpdateMobEffect {
                entity_id,
                effect_id,
                amplifier,
                duration,
                flags,
            } => {
                if entity_id == self.local_entity_id {
                    let secs = (duration.max(20) as f32) / 20.0;
                    let is_ambient = (flags & 0x01) != 0;
                    match effect_id {
                        0 => {
                            self.speed_effect_amp = (amplifier + 1).max(1);
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::Speed,
                                secs,
                                is_ambient,
                            );
                        }
                        2 => {
                            self.haste_level = (amplifier + 1).clamp(1, 255) as u8;
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::Haste,
                                secs,
                                is_ambient,
                            );
                        }
                        3 => self.mining_fatigue_level = (amplifier + 1).clamp(1, 255) as u8,
                        7 => {
                            self.player.effects.jump_boost_amp =
                                Some(amplifier.clamp(0, 255) as u8);
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::JumpBoost,
                                secs,
                                is_ambient,
                            );
                        }
                        8 => self.nausea_timer = secs.max(2.0),
                        9 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Regeneration,
                            secs,
                            is_ambient,
                        ),
                        11 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::FireResistance,
                            secs,
                            is_ambient,
                        ),
                        12 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::WaterBreathing,
                            secs,
                            is_ambient,
                        ),
                        14 => self.blindness_timer = secs.max(2.0),
                        15 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::NightVision,
                            secs,
                            is_ambient,
                        ),
                        16 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Hunger,
                            secs,
                            is_ambient,
                        ),
                        18 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Poison,
                            secs,
                            is_ambient,
                        ),
                        19 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Wither,
                            secs,
                            is_ambient,
                        ),
                        21 => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Absorption,
                            secs,
                            is_ambient,
                        ),
                        24 => {
                            self.player.effects.levitation_amp = Some(amplifier.clamp(0, 255) as u8)
                        }
                        1 => {
                            self.player.effects.slowness_amp = Some(amplifier.clamp(0, 255) as u8);
                        }
                        27 => self.player.effects.slow_falling = true,
                        30 => self.player.effects.dolphins_grace = true,
                        32 => self.darkness_timer = secs.max(2.0),
                        _ => {}
                    }
                }
            }
            WorldEvent::RemoveMobEffect {
                entity_id,
                effect_id,
            } => {
                if entity_id == self.local_entity_id {
                    match effect_id {
                        0 => {
                            self.speed_effect_amp = 0;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::Speed);
                        }
                        1 => {
                            self.player.effects.slowness_amp = None;
                        }
                        2 => {
                            self.haste_level = 0;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::Haste);
                        }
                        3 => self.mining_fatigue_level = 0,
                        7 => {
                            self.player.effects.jump_boost_amp = None;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::JumpBoost);
                        }
                        8 => self.nausea_timer = 0.0,
                        9 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Regeneration),
                        11 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::FireResistance),
                        12 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::WaterBreathing),
                        14 => self.blindness_timer = 0.0,
                        15 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::NightVision),
                        16 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Hunger),
                        18 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Poison),
                        19 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Wither),
                        21 => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Absorption),
                        24 => self.player.effects.levitation_amp = None,
                        27 => self.player.effects.slow_falling = false,
                        30 => self.player.effects.dolphins_grace = false,
                        32 => self.darkness_timer = 0.0,
                        _ => {}
                    }
                }
            }
            WorldEvent::SetPassengers {
                vehicle_id,
                passenger_ids,
            } => {
                self.entities.set_passengers(vehicle_id, &passenger_ids);
                if passenger_ids.contains(&self.local_entity_id) {
                    self.riding_vehicle_id = Some(vehicle_id);
                    self.riding_vehicle_vel = SimVec3::default();
                    self.riding_vehicle_yaw = self
                        .entities
                        .get(vehicle_id)
                        .map(|e| e.yaw)
                        .unwrap_or(self.camera.yaw);
                    self.horse_jump_charge = 0.0;
                    self.horse_jump_charging = false;
                    self.elytra_gliding = false;
                    self.elytra_firework_boost_ticks = 0;
                } else if self.riding_vehicle_id == Some(vehicle_id) {
                    self.riding_vehicle_id = None;
                    self.riding_vehicle_vel = SimVec3::default();
                    self.horse_jump_charge = 0.0;
                    self.horse_jump_charging = false;
                    self.last_vehicle_input_flags = 0;
                }
            }
            WorldEvent::BedrockEmote {
                entity_id,
                emote_id,
            } => {
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.bedrock_native.last_emote_label =
                        Some((format!("Emote #{entity_id}: {emote_id}"), 3.0));
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (entity_id, emote_id);
            }
            WorldEvent::EntityMetadataFlags { entity_id, flags } => {
                self.entities.set_metadata_flags(entity_id, flags);
            }
            WorldEvent::EntityItemData {
                entity_id,
                item_id,
                count,
                enchanted,
            } => {
                self.entities
                    .set_item_slot(entity_id, item_id, count, enchanted);
            }
            WorldEvent::EntityFrameRotation {
                entity_id,
                rotation,
            } => {
                self.entities.set_item_frame_rotation(entity_id, rotation);
            }
            WorldEvent::EntityPaintingVariant {
                entity_id,
                variant_id,
            } => {
                self.entities.set_painting_variant(entity_id, variant_id);
            }
            WorldEvent::EntityBabyFlag { entity_id, is_baby } => {
                self.entities.set_is_baby(entity_id, is_baby);
            }
            WorldEvent::EntityCreeperState { entity_id, state } => {
                self.entities.set_creeper_state(entity_id, state);
            }
            WorldEvent::EntitySkinLayers { entity_id, mask } => {
                self.entities.set_skin_layers_mask(entity_id, mask);
                self.entities.set_mob_data_byte(entity_id, mask);
            }
            WorldEvent::EntityDataBatch {
                entity_id,
                flags,
                item_slot,
                item_frame_rotation,
                painting_variant,
                is_baby,
                creeper_state,
                skin_layers_mask,
                mob_data_byte,
                mob_bool_flag,
                variant_id,
                health,
            } => {
                if let Some(f) = flags {
                    self.entities.set_metadata_flags(entity_id, f);
                }
                if let Some((item_id, count, enchanted)) = item_slot {
                    self.entities
                        .set_item_slot(entity_id, item_id, count, enchanted);
                }
                if let Some(rot) = item_frame_rotation {
                    self.entities.set_item_frame_rotation(entity_id, rot);
                }
                if let Some(vid) = painting_variant {
                    self.entities.set_painting_variant(entity_id, vid);
                }
                if let Some(baby) = is_baby {
                    self.entities.set_is_baby(entity_id, baby);
                }
                if let Some(state) = creeper_state {
                    self.entities.set_creeper_state(entity_id, state);
                }
                if let Some(mask) = skin_layers_mask {
                    self.entities.set_skin_layers_mask(entity_id, mask);
                }
                if let Some(b) = mob_data_byte {
                    self.entities.set_mob_data_byte(entity_id, b);
                }
                if let Some(flag) = mob_bool_flag {
                    self.entities.set_mob_bool_flag(entity_id, flag);
                }
                if let Some(vid) = variant_id {
                    self.entities.set_variant_id(entity_id, vid);
                }
                if let Some(hp) = health {
                    self.entities.set_entity_health(entity_id, hp);
                }
            }
            WorldEvent::EntityEquipment { entity_id, slots } => {
                self.entities.set_equipment(entity_id, &slots);
            }
            WorldEvent::EntityEvent { id, status } => match status {
                35 => {
                    if id == self.local_entity_id {
                        self.totem_anim.trigger();
                        self.particles.spawn_totem_of_undying(Vec3::new(
                            self.player.pos.x as f32,
                            self.player.pos.y as f32 + 0.9,
                            self.player.pos.z as f32,
                        ));
                        self.audio.play(SoundEvent::LevelUp);
                    } else if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        self.particles.spawn_totem_of_undying(Vec3::new(
                            ent.pos[0] as f32,
                            ent.pos[1] as f32 + 0.9,
                            ent.pos[2] as f32,
                        ));
                    }
                }
                2 => {
                    self.entities.trigger_hurt(id);
                    if id == self.local_entity_id {
                        self.damage_flash = 1.0;
                        self.audio.play(SoundEvent::Hurt);
                    }
                }
                3 => {
                    self.entities.trigger_death(id);
                    if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        self.particles.spawn_death_puff(Vec3::new(
                            ent.pos[0] as f32,
                            ent.pos[1] as f32 + 0.8,
                            ent.pos[2] as f32,
                        ));
                    }
                }
                17 => {
                    // W49: Firework rocket explosion entity event
                    if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        let origin =
                            Vec3::new(ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32);
                        let fw = rc_proto::FireworkExplosion::fallback_for_entity(id);
                        self.particles.spawn_firework_explosion(
                            origin,
                            fw.shape,
                            &fw.colors,
                            &fw.fade_colors,
                            fw.has_trail,
                            fw.has_twinkle,
                            self.camera.pos,
                        );
                        self.audio.play(SoundEvent::BreakStone);
                    }
                }
                _ => {}
            },
            other => return Some(other),
        }
        None
    }

    /// Container, inventory slot, recipe book, merchant, map & vitals events.
    fn dispatch_inventory_event(&mut self, wev: WorldEvent) -> Option<WorldEvent> {
        match wev {
            WorldEvent::HealthUpdate {
                health,
                food,
                saturation,
            } => {
                let safe_health = if health.is_finite() {
                    health.clamp(0.0, 20.0)
                } else {
                    self.inventory.health
                };
                if safe_health < self.inventory.health - 0.1 {
                    self.damage_flash = 1.0;
                    self.audio.play(SoundEvent::Hurt);
                }
                self.inventory.health = safe_health;
                self.inventory.hunger = (food as f32).clamp(0.0, 20.0);
                if saturation.is_finite() {
                    self.inventory.saturation = saturation.clamp(0.0, 20.0);
                }
                if safe_health <= 0.0 && self.screen != ScreenState::Dead {
                    self.set_screen(ScreenState::Dead);
                }
            }
            WorldEvent::ExperienceUpdate {
                progress, level, ..
            } => {
                if progress.is_finite() {
                    self.inventory.xp_progress = progress.clamp(0.0, 1.0);
                }
                self.inventory.xp_level = level.max(0) as u32;
            }
            WorldEvent::HeldSlotUpdate { slot } => {
                self.inventory.selected_slot = (slot as usize).min(8);
                self.last_selected_slot = self.inventory.selected_slot;
            }
            WorldEvent::ContainerOpen {
                window_id,
                window_type,
                title,
            } => {
                self.remote_window_id = Some(window_id);
                self.remote_window_state_id = 0;
                let menu_name = self
                    .registry_store
                    .resolve_menu_type_name(window_type)
                    .map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
                let is_lectern = menu_name == Some("lectern") || (menu_name.is_none() && window_type == 17);
                if is_lectern {
                    self.vanilla_modals
                        .open_lectern_book(window_id, title.clone());
                    self.set_cursor_grab(false);
                    self.set_toast(format!("讲台: {title}"));
                } else {
                    self.inventory
                        .open_remote_container(window_id, window_type, title.clone());
                    let target_screen = match menu_name {
                        Some("anvil") => ScreenState::Anvil,
                        Some("beacon") => ScreenState::Beacon,
                        Some("blast_furnace" | "furnace" | "smoker") => ScreenState::Furnace,
                        Some("brewing_stand") => ScreenState::BrewingStand,
                        Some("crafting") => ScreenState::CraftingTable,
                        Some("enchantment") => ScreenState::EnchantingTable,
                        Some("grindstone") => ScreenState::Grindstone,
                        Some("loom") => ScreenState::Loom,
                        Some("merchant") => ScreenState::VillagerTrade,
                        Some("smithing") => ScreenState::SmithingTable,
                        Some("cartography_table") => ScreenState::CartographyTable,
                        Some("stonecutter") => ScreenState::Stonecutter,
                        Some("crafter_3x3") => ScreenState::Crafter,
                        Some(_) => ScreenState::Chest,
                        None => match window_type {
                            7 => ScreenState::Anvil,
                            8 => ScreenState::Beacon,
                            11 | 15 | 23 => ScreenState::Furnace,
                            12 => ScreenState::BrewingStand,
                            13 => ScreenState::CraftingTable,
                            14 => ScreenState::EnchantingTable,
                            18 => ScreenState::Grindstone,
                            19 => ScreenState::Loom,
                            20 => ScreenState::VillagerTrade,
                            21 => ScreenState::CartographyTable,
                            22 => ScreenState::SmithingTable,
                            24 => ScreenState::Crafter,
                            25 => ScreenState::Stonecutter,
                            _ => ScreenState::Chest,
                        },
                    };
                    self.set_screen(target_screen);
                    self.set_toast(format!("Container: {title}"));
                }
            }
            WorldEvent::ContainerClose { window_id } => {
                self.inventory.close_remote_container(window_id);
                if self.vanilla_modals.book_lectern_window_id == Some(window_id) {
                    self.vanilla_modals.book_open = false;
                    self.vanilla_modals.book_lectern_window_id = None;
                    self.set_cursor_grab(self.screen.captures_cursor());
                }
                if self.remote_window_id == Some(window_id) {
                    self.remote_window_id = None;
                    self.remote_window_state_id = 0;
                    if matches!(
                        self.screen,
                        ScreenState::Chest
                            | ScreenState::CraftingTable
                            | ScreenState::Furnace
                            | ScreenState::BrewingStand
                            | ScreenState::VillagerTrade
                            | ScreenState::SmithingTable
                            | ScreenState::Anvil
                            | ScreenState::EnchantingTable
                            | ScreenState::Stonecutter
                            | ScreenState::Loom
                            | ScreenState::Grindstone
                            | ScreenState::CartographyTable
                            | ScreenState::Beacon
                            | ScreenState::Crafter
                    ) {
                        self.set_screen(ScreenState::InGame);
                    }
                }
            }
            WorldEvent::ContainerSetSlot {
                window_id,
                state_id,
                slot,
                item_count,
                item_id,
                components,
            } => {
                record_container_state_id(
                    self.remote_window_id,
                    &mut self.remote_window_state_id,
                    window_id,
                    state_id,
                );
                self.inventory.apply_server_container_slot(
                    window_id,
                    state_id,
                    slot,
                    item_count,
                    item_id,
                    components,
                    &mut self.offhand_slot,
                );
                if (window_id == 0 && slot == 6) || (window_id == -2 && slot == 38) {
                    self.local_chest_elytra_intact =
                        self.inventory.armor_stacks[1].as_ref().is_some_and(|s| {
                            let is_elytra = self.inventory.catalog[s.catalog_idx].id == "elytra";
                            let intact = s.components.as_ref().is_none_or(|c| {
                                match (c.damage, c.max_damage) {
                                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                                    _ => true,
                                }
                            });
                            is_elytra && intact
                        });
                }
            }
            WorldEvent::ContainerSetContent {
                window_id,
                state_id,
                slots,
                slot_components,
                carried,
                carried_components,
            } => {
                record_container_state_id(
                    self.remote_window_id,
                    &mut self.remote_window_state_id,
                    window_id,
                    state_id,
                );
                // N23: Unconditionally overwrite local prediction & cancel any unfinished drag state.
                self.inventory.apply_server_container_content(
                    window_id,
                    state_id,
                    &slots,
                    &slot_components,
                    carried,
                    carried_components,
                    &mut self.offhand_slot,
                );
                if window_id == 0 {
                    self.local_chest_elytra_intact =
                        self.inventory.armor_stacks[1].as_ref().is_some_and(|s| {
                            let is_elytra = self.inventory.catalog[s.catalog_idx].id == "elytra";
                            let intact = s.components.as_ref().is_none_or(|c| {
                                match (c.damage, c.max_damage) {
                                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                                    _ => true,
                                }
                            });
                            is_elytra && intact
                        });
                }
            }
            WorldEvent::SetCooldown {
                cooldown_group,
                ticks,
            } => {
                self.inventory.set_item_cooldown(&cooldown_group, ticks);
            }
            WorldEvent::UpdateRecipes {
                property_set_count,
                stonecutter_count,
            } => {
                self.push_chat(format!(
                    "[Recipes] Synced {property_set_count} property sets, {stonecutter_count} stonecutter recipes"
                ));
            }
            WorldEvent::RecipeBookAdd { entries, replace } => {
                #[cfg(feature = "bedrock-experimental")]
                {
                    let notify = self.recipe_book.apply_recipe_book_add(&entries, replace);
                    if notify > 0 {
                        let label = if notify == 1 {
                            entries
                                .iter()
                                .find(|e| e.show_notification)
                                .and_then(|e| e.result_item_id)
                                .and_then(|id| self.inventory.catalog.get(id.max(0) as usize))
                                .map(|d| format!("解锁新配方: {}", d.name))
                                .unwrap_or_else(|| "解锁了 1 个新配方!".to_owned())
                        } else {
                            format!("解锁了 {notify} 个新配方!")
                        };
                        self.set_toast(label);
                        self.audio.play(SoundEvent::UiClick);
                    }
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (entries, replace);
            }
            WorldEvent::RecipeBookRemove { display_ids } => {
                #[cfg(feature = "bedrock-experimental")]
                self.recipe_book.apply_recipe_book_remove(&display_ids);
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = display_ids;
            }
            WorldEvent::RecipeBookSettings {
                crafting_open,
                crafting_filtered,
                furnace_open,
                furnace_filtered,
                blast_furnace_open,
                blast_furnace_filtered,
                smoker_open,
                smoker_filtered,
            } => {
                #[cfg(feature = "bedrock-experimental")]
                self.recipe_book.apply_recipe_book_settings(
                    crafting_open,
                    crafting_filtered,
                    furnace_open,
                    furnace_filtered,
                    blast_furnace_open,
                    blast_furnace_filtered,
                    smoker_open,
                    smoker_filtered,
                );
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (
                    crafting_open,
                    crafting_filtered,
                    furnace_open,
                    furnace_filtered,
                    blast_furnace_open,
                    blast_furnace_filtered,
                    smoker_open,
                    smoker_filtered,
                );
            }
            WorldEvent::OpenBook { hand } => {
                let slot = if hand == 1 {
                    40
                } else {
                    self.inventory.selected_slot as i32
                };
                let stack = if hand == 1 {
                    self.inventory.offhand_stack.as_ref()
                } else {
                    self.inventory.hotbar[self.inventory.selected_slot].as_ref()
                };
                let item_id = stack
                    .and_then(|st| self.inventory.catalog.get(st.catalog_idx))
                    .map(|c| c.id)
                    .unwrap_or("");
                let is_writable = item_id == "writable_book";
                let custom_title = stack
                    .and_then(|st| st.components.as_ref())
                    .and_then(|c| c.custom_name.as_ref())
                    .map(|tc| {
                        rc_proto::text_component::flatten_text_component(tc, &|_| None)
                            .into_iter()
                            .map(|sp| sp.text)
                            .collect::<String>()
                    });
                self.vanilla_modals
                    .open_hand_book(slot, is_writable, custom_title);
                self.set_cursor_grab(false);
            }
            WorldEvent::ContainerSetData {
                property, value, ..
            } => {
                self.vanilla_modals
                    .apply_container_property_for_screen(self.screen, property, value);
                match self.screen {
                    ScreenState::Furnace => match property {
                        0 => self.inventory.furnace.burn_remaining = (value.max(0) as f32) / 20.0,
                        1 => self.inventory.furnace.burn_max = (value.max(1) as f32) / 20.0,
                        2 => self.inventory.furnace.smelt_progress = (value.max(0) as f32) / 20.0,
                        3 => self.inventory.furnace.smelt_duration = (value.max(1) as f32) / 20.0,
                        _ => {}
                    },
                    ScreenState::BrewingStand => match property {
                        0 => {
                            let ticks_left = value.clamp(0, 400) as f32;
                            self.inventory.brewing_stand.brew_secs = (400.0 - ticks_left) / 20.0;
                        }
                        1 => {
                            self.inventory.brewing_stand.fuel_uses = value.clamp(0, 20) as u8;
                        }
                        _ => {}
                    },
                    ScreenState::Anvil if property == 0 => {
                        self.vanilla_modals.anvil_cost = value.max(0);
                    }
                    ScreenState::Crafter if (0..=8).contains(&property) => {
                        self.inventory
                            .set_crafter_slot_disabled(property as usize, value != 0);
                    }
                    _ => {}
                }
            }
            WorldEvent::MapItemData {
                map_id,
                scale,
                locked,
                decorations,
                x,
                z,
                w,
                h,
                data,
            } => {
                self.map_store.update_map_with_decorations(
                    map_id,
                    scale,
                    locked,
                    decorations,
                    x,
                    z,
                    w,
                    h,
                    &data,
                );
                if let (Some(canvas), Some(r)) =
                    (self.map_store.maps.get(&map_id), self.renderer.as_mut())
                {
                    let rgba = canvas.to_rgba_128x128();
                    let _ = r.upload_map_canvas(map_id, &rgba);
                }
            }
            WorldEvent::MerchantOffers {
                window_id, offers, ..
            } => {
                if self.remote_window_id.is_some() && self.remote_window_id != Some(window_id) {
                    return None;
                }
                self.vanilla_modals.merchant_offers = offers
                    .into_iter()
                    .map(
                        |(cost_a_id, cost_a_count, result_id, result_count, uses, max_uses)| {
                            ui::vanilla_modals::MerchantOffer {
                                cost_a_id,
                                cost_a_count,
                                result_id,
                                result_count,
                                uses,
                                max_uses,
                            }
                        },
                    )
                    .collect();
            }
            WorldEvent::BedrockInventoryContent { .. }
            | WorldEvent::BedrockInventorySlot { .. } => {}
            other => return Some(other),
        }
        None
    }

    /// Chat, titles, BossBar, Tab list, scoreboard, advancements, forms & UI overlay events.
    fn dispatch_ui_event(&mut self, wev: WorldEvent) {
        match wev {
            WorldEvent::CommandsTree { root_commands } => {
                self.brigadier_root_commands = root_commands;
            }
            WorldEvent::Chat {
                message,
                component,
                trust,
                sender_uuid: packet_sender_uuid,
                ..
            } => {
                let spans = if let Some(comp) = component.as_ref() {
                    crate::i18n::flatten_component_i18n(comp)
                } else {
                    let localized = crate::i18n::localize_server_chat(&message);
                    crate::i18n::flatten_text_or_component(&localized, None)
                };
                let plain = {
                    let p = rc_proto::text_component::spans_plain_text(&spans);
                    if p.is_empty() {
                        crate::i18n::localize_server_chat(&message)
                    } else {
                        p
                    }
                };
                let sender_uuid = packet_sender_uuid.or_else(|| {
                    component
                        .as_ref()
                        .and_then(crate::ui::screens::social::extract_sender_from_component)
                        .and_then(|sender_name| {
                            self.mp_hud
                                .players
                                .iter()
                                .find(|(_, info)| info.name.eq_ignore_ascii_case(&sender_name))
                                .map(|(uuid, _)| *uuid)
                        })
                });
                if self
                    .vanilla_modals
                    .is_chat_blocked(sender_uuid, component.as_ref(), &plain)
                {
                    return;
                }
                self.push_chat_styled(plain, spans, trust);
            }
            WorldEvent::TitleText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_title_styled(text, spans);
            }
            WorldEvent::SubtitleText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_subtitle_styled(text, spans);
            }
            WorldEvent::ActionBarText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_action_bar_styled(text, spans);
            }
            WorldEvent::TitlesAnimation {
                fade_in,
                stay,
                fade_out,
            } => {
                self.mp_hud.set_title_times(fade_in, stay, fade_out);
            }
            WorldEvent::BossBar { uuid, action } => {
                self.mp_hud.apply_boss_bar(uuid, action);
            }
            WorldEvent::PlayerInfoUpdate { entries } => {
                for e in &entries {
                    if let Some(url) = &e.skin_url {
                        self.net_cache
                            .request_skin(e.uuid, url.clone(), e.skin_is_slim);
                    }
                    if let Some(cape_url) = &e.cape_url {
                        self.net_cache.request_cape(e.uuid, cape_url.clone());
                    }
                }
                self.mp_hud.apply_player_info_update(entries);
            }
            WorldEvent::PlayerInfoRemove { uuids } => {
                self.mp_hud.apply_player_info_remove(&uuids);
            }
            WorldEvent::ScoreboardObjective {
                name,
                mode,
                display_name,
                display_component,
            } => {
                if mode == 1 {
                    self.mp_hud.scoreboard.remove_objective(&name);
                } else {
                    let spans = crate::i18n::flatten_text_or_component(
                        &display_name,
                        display_component.as_ref(),
                    );
                    self.mp_hud.scoreboard.upsert_objective_styled(
                        name.clone(),
                        display_name,
                        spans,
                    );
                    // Bedrock 0x6B SetDisplayObjective combines upsert + sidebar activation
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        self.mp_hud.scoreboard.set_sidebar(name);
                    }
                }
            }
            WorldEvent::ScoreboardDisplay { position, name } => {
                self.mp_hud.scoreboard.set_display_slot(position, name);
            }
            WorldEvent::ScoreboardScore {
                owner,
                objective,
                score,
                display_name,
                display_component,
            } => {
                let raw_lbl = display_name.as_deref().unwrap_or(&owner);
                let spans =
                    crate::i18n::flatten_text_or_component(raw_lbl, display_component.as_ref());
                self.mp_hud.scoreboard.set_score_styled(
                    &objective,
                    owner,
                    display_name,
                    spans,
                    score,
                );
            }
            WorldEvent::ScoreboardReset { owner, objective } => {
                self.mp_hud
                    .scoreboard
                    .reset_score(&owner, objective.as_deref());
            }
            WorldEvent::CommandSuggestions { matches, .. } => {
                self.chat_suggestions = matches;
                self.chat_suggestion_idx = 0;
            }
            WorldEvent::CustomPayload { channel, data } => {
                if channel == "minecraft:brand" {
                    let mut c = 0usize;
                    if let Ok(brand) = rc_proto::read_string(&data, &mut c, 256) {
                        self.push_chat(format!("[Server] Brand: {brand}"));
                    }
                }
            }
            WorldEvent::TeamUpdate {
                name,
                mode,
                prefix,
                suffix,
                color,
                entities,
            } => {
                self.teams
                    .apply(name, mode, prefix, suffix, color, entities);
            }
            WorldEvent::OpenSignEditor { x, y, z, is_front } => {
                let st = self.world.get_block(x, y, z);
                let bname = self.registry.get(st).name.as_ref();
                let wood = ui::vanilla_modals::detect_sign_wood_type(bname);
                let existing = self.block_entities.signs.get(&[x, y, z]).map(|s| {
                    if is_front {
                        s.front_text.lines.clone()
                    } else {
                        s.back_text.lines.clone()
                    }
                });
                self.vanilla_modals
                    .open_sign_editor([x, y, z], is_front, wood, existing);
                self.set_cursor_grab(false);
                let side_label = if is_front { "正面" } else { "背面" };
                self.push_chat(format!("[告示牌] 正在编辑 {wood} 告示牌（{side_label}）({x}, {y}, {z})，按 ESC 或点击完成保存"));
            }
            WorldEvent::TabListHeaderFooter {
                header,
                footer,
                header_component,
                footer_component,
            } => {
                self.mp_hud.set_tab_header_footer(
                    header,
                    header_component.as_ref(),
                    footer,
                    footer_component.as_ref(),
                );
            }
            WorldEvent::AdvancementUnlocked { id, title } => {
                self.vanilla_modals.record_advancement(id, title.clone());
                let heading = if self.edition_state.edition == rc_proto::ServerEdition::Java {
                    "Advancement Made!"
                } else {
                    "Achievement Unlocked!"
                };
                self.edition_state.push_notice(
                    crate::edition::NoticeKind::Milestone,
                    heading,
                    title,
                );
            }
            WorldEvent::AdvancementsSync {
                reset,
                added,
                removed,
            } => {
                if reset {
                    self.vanilla_modals.unlocked_advancements.clear();
                }
                if !removed.is_empty() {
                    self.vanilla_modals
                        .unlocked_advancements
                        .retain(|(id, _)| !removed.iter().any(|r| r == id));
                }
                let mut last_new: Option<String> = None;
                for (id, title) in added {
                    let already = self
                        .vanilla_modals
                        .unlocked_advancements
                        .iter()
                        .any(|(u, _)| u == &id);
                    if !already {
                        self.vanilla_modals.record_advancement(id, title.clone());
                        last_new = Some(title);
                    }
                }
                if let Some(title) = last_new {
                    let heading = if self.edition_state.edition == rc_proto::ServerEdition::Bedrock
                    {
                        "Achievement Unlocked!"
                    } else {
                        "Advancement Made!"
                    };
                    self.edition_state.push_notice(
                        crate::edition::NoticeKind::Milestone,
                        heading,
                        title,
                    );
                }
            }
            WorldEvent::AwardStats { entries } => {
                for (cat, stat, val) in entries {
                    self.vanilla_modals.upsert_typed_stat(cat, stat, val);
                    self.vanilla_modals
                        .record_stat(format!("STAT_{cat}_{stat}"), val);
                }
            }
            WorldEvent::BedrockModalForm { form_id, form_json } => {
                #[cfg(feature = "bedrock-experimental")]
                self.bedrock_native.open_form(form_id, &form_json);
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (form_id, form_json);
            }
            WorldEvent::ServerLinks { links } => {
                self.vanilla_modals.server_links = links.clone();
                self.registry_store.server_links = links
                    .into_iter()
                    .map(|(label, url)| rc_proto::java_registry::ServerLinkEntry { label, url })
                    .collect();
            }
            WorldEvent::BedrockToast { title, content } => {
                self.edition_state.push_notice(
                    crate::edition::NoticeKind::Milestone,
                    &title,
                    content,
                );
            }
            _ => {}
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
            if dirty_sections.len() >= 8 {
                let reg_arc = std::sync::Arc::new(self.registry.clone());
                for sp in dirty_sections {
                    let window = std::sync::Arc::new(self.world.section_window(sp));
                    self.async_mesher
                        .submit(sp, window, std::sync::Arc::clone(&reg_arc));
                }
            } else {
                let built: Vec<(SectionPos, SectionMesh)> = dirty_sections
                    .into_iter()
                    .map(|sp| (sp, mesh_section(&self.world, &self.registry, sp)))
                    .collect();
                for (sp, mesh) in built {
                    let tints = self.resolve_section_biome_tints(sp);
                    if let Some(renderer) = self.renderer.as_mut() {
                        renderer.upsert_section_mesh(sp, &mesh, tints);
                    }
                    if mesh.is_empty() {
                        self.mesh_cache.remove(&sp);
                    } else {
                        self.mesh_cache.insert(sp, mesh);
                    }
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
