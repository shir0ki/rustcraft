//! Non-blocking bridge between the async `tokio` vanilla backend connection
//! and the high-FPS `wgpu` frontend render thread.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use rc_proto::bedrock::{BedrockClientConn, ping_bedrock_server};
use rc_proto::nethernet::{
    BedrockItemInstance, NetherNetClientConn, encode_item_instance, parse_add_actor,
    parse_boss_event, parse_change_dimension_full, parse_container_open, parse_entity_event,
    parse_inventory_content, parse_inventory_slot, parse_level_event, parse_move_actor_absolute,
    parse_move_actor_delta, parse_remove_entity, parse_respawn, parse_set_time,
    parse_sub_chunk_response, parse_text_chat, parse_update_attributes_vitals_with_tick,
    parse_update_block, parse_update_trade, probe_nethernet_http,
};
use rc_proto::chunk::{DecodedChunk, DecodedSection};
use rc_proto::conn::VanillaClientConn;
use rc_proto::{
    BEDROCK_LATEST_PROTOCOL, BossBarAction, JAVA_LATEST_PROTOCOL, ProtoError, ServerEdition,
    WorldEvent, detect_server_protocol,
};
use rc_world::{BlockRegistry, ChunkSection, SECTION_SIZE, SectionPos, World};

/// Incoming world deltas pushed from the network thread to the renderer.
#[derive(Debug)]
pub enum NetEvent {
    Connected { protocol_version: i32 },
    RegistrySynced(rc_proto::java_registry::VanillaRegistryStore),
    ChunkLoaded(DecodedChunk),
    World(WorldEvent),
    Error(String),
}

/// Outgoing player actions pushed from the 20 Hz frontend loop to the server.
#[derive(Debug)]
#[allow(dead_code)]
pub enum NetCmd {
    MoveLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    Dig {
        x: i32,
        y: i32,
        z: i32,
        face: u8,
    },
    DigAction {
        status: i32,
        x: i32,
        y: i32,
        z: i32,
        face: u8,
    },
    ReleaseUseItem,
    Place {
        x: i32,
        y: i32,
        z: i32,
        face: i32,
    },
    Chat(String),
    Command(String),
    HeldSlot(u16),
    Swing { main_hand: bool },
    InteractEntity { entity_id: i32, attack: bool, sneaking: bool },
    PlayerCommand { entity_id: i32, action_id: i32 },
    Respawn,
    SwapOffhand,
    ContainerClick { window_id: i32, state_id: i32, slot: i16, button: i8, mode: i32 },
    ContainerClose { window_id: i32 },
    CommandSuggest { id: i32, text: String },
    ResourcePackResponse { uuid: [u8; 16], result: i32 },
    CustomPayload { channel: String, data: Vec<u8> },
    CookieResponse { key: String, payload: Option<Vec<u8>> },
    PlayerAbilities { flying: bool },
    UseItem { hand: i32, yaw: f32, pitch: f32 },
    DropItem { entire_stack: bool },
    SignUpdate { x: i32, y: i32, z: i32, is_front: bool, lines: [String; 4] },
    RenameItem(String),
    MoveVehicle { x: f64, y: f64, z: f64, yaw: f32, pitch: f32 },
    PlayerInput(u8),
    PickItemFromBlock { x: i32, y: i32, z: i32, include_data: bool },
    PlaceRecipe { window_id: i32, recipe_id: i32, make_all: bool },
    EnchantItem { window_id: i32, button_id: u8 },
    ContainerButtonClick { window_id: i32, button_id: u8 },
    SelectTrade { slot: i32 },
    SetBeacon { primary_effect: Option<i32>, secondary_effect: Option<i32> },
    BedrockFormResponse { form_id: u32, json_data: String },
    BedrockItemStackRequest { req_id: i32, src_slot: u8, dst_slot: u8, count: u8 },
    BedrockEmote(String),
}

pub struct NetBridge {
    rx: Receiver<NetEvent>,
    tx: Sender<NetCmd>,
    seq: i32,
    pub target_label: String,
}

#[allow(dead_code)]
impl NetBridge {
    /// Spawn a background network thread connecting to a vanilla Java backend.
    /// When `protocol_version` is `None`, auto-detects the server's protocol via SLP ping.
    pub fn spawn(
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
    ) -> Self {
        Self::spawn_with_cookies(host, port, username, protocol_version, edition, HashMap::new())
    }

    pub fn spawn_with_cookies(
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
    ) -> Self {
        Self::spawn_with_session(
            host,
            port,
            username,
            protocol_version,
            edition,
            initial_cookies,
            None,
        )
    }

    pub fn spawn_with_session(
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
        mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
    ) -> Self {
        let (ev_tx, ev_rx) = mpsc::channel::<NetEvent>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<NetCmd>();
        let target_label = format!("[{}] {host}:{port}", edition.badge());

        thread::Builder::new()
            .name("rc-net".to_owned())
            .spawn(move || {
                let rt = match tokio::runtime::Runtime::new() {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ev_tx.send(NetEvent::Error(e.to_string()));
                        return;
                    }
                };
                let res = match edition {
                    ServerEdition::Java => rt.block_on(run_session(
                        host,
                        port,
                        username,
                        protocol_version,
                        initial_cookies,
                        mojang_session,
                        ev_tx.clone(),
                        cmd_rx,
                    )),
                    ServerEdition::Bedrock => rt.block_on(run_bedrock_session(
                        host,
                        port,
                        username,
                        protocol_version,
                        ev_tx.clone(),
                        cmd_rx,
                    )),
                };
                if let Err(err) = res {
                    let _ = ev_tx.send(NetEvent::Error(err.to_string()));
                }
            })
            .expect("spawn rc-net thread");

        Self {
            rx: ev_rx,
            tx: cmd_tx,
            seq: 1,
            target_label,
        }
    }

    pub fn try_recv(&self) -> Result<NetEvent, TryRecvError> {
        self.rx.try_recv()
    }

    pub fn send_move_look(&self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32, on_ground: bool) {
        let _ = self.tx.send(NetCmd::MoveLook {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
        });
    }

    pub fn send_dig(&mut self, x: i32, y: i32, z: i32, face: u8) {
        let _ = self.tx.send(NetCmd::Dig { x, y, z, face });
        self.seq = self.seq.wrapping_add(1);
    }

    pub fn send_dig_action(&mut self, status: i32, x: i32, y: i32, z: i32, face: u8) {
        let _ = self.tx.send(NetCmd::DigAction { status, x, y, z, face });
        self.seq = self.seq.wrapping_add(1);
    }

    pub fn send_release_use_item(&self) {
        let _ = self.tx.send(NetCmd::ReleaseUseItem);
    }

    pub fn send_place(&mut self, x: i32, y: i32, z: i32, face: i32) {
        let _ = self.tx.send(NetCmd::Place { x, y, z, face });
        self.seq = self.seq.wrapping_add(1);
    }

    pub fn send_chat(&self, text: impl Into<String>) {
        let s = text.into();
        if s.starts_with('/') {
            let _ = self.tx.send(NetCmd::Command(s));
        } else {
            let _ = self.tx.send(NetCmd::Chat(s));
        }
    }

    pub fn send_held_slot(&self, slot: u16) {
        let _ = self.tx.send(NetCmd::HeldSlot(slot));
    }

    pub fn send_swing(&self, main_hand: bool) {
        let _ = self.tx.send(NetCmd::Swing { main_hand });
    }

    pub fn send_interact_entity(&self, entity_id: i32, attack: bool, sneaking: bool) {
        let _ = self.tx.send(NetCmd::InteractEntity {
            entity_id,
            attack,
            sneaking,
        });
    }

    pub fn send_player_command(&self, entity_id: i32, action_id: i32) {
        let _ = self.tx.send(NetCmd::PlayerCommand {
            entity_id,
            action_id,
        });
    }

    pub fn send_respawn(&self) {
        let _ = self.tx.send(NetCmd::Respawn);
    }

    pub fn send_swap_offhand(&self) {
        let _ = self.tx.send(NetCmd::SwapOffhand);
    }

    pub fn send_container_click(&self, window_id: i32, state_id: i32, slot: i16, button: i8, mode: i32) {
        let _ = self.tx.send(NetCmd::ContainerClick { window_id, state_id, slot, button, mode });
    }

    pub fn send_container_close(&self, window_id: i32) {
        let _ = self.tx.send(NetCmd::ContainerClose { window_id });
    }

    pub fn send_command_suggest(&self, id: i32, text: String) {
        let _ = self.tx.send(NetCmd::CommandSuggest { id, text });
    }

    pub fn send_resource_pack_response(&self, uuid: [u8; 16], result: i32) {
        let _ = self.tx.send(NetCmd::ResourcePackResponse { uuid, result });
    }

    pub fn send_custom_payload(&self, channel: String, data: Vec<u8>) {
        let _ = self.tx.send(NetCmd::CustomPayload { channel, data });
    }

    pub fn send_cookie_response(&self, key: String, payload: Option<Vec<u8>>) {
        let _ = self.tx.send(NetCmd::CookieResponse { key, payload });
    }

    pub fn send_player_abilities(&self, flying: bool) {
        let _ = self.tx.send(NetCmd::PlayerAbilities { flying });
    }

    pub fn send_use_item(&self, hand: i32, yaw: f32, pitch: f32) {
        let _ = self.tx.send(NetCmd::UseItem { hand, yaw, pitch });
    }

    pub fn send_drop_item(&self, entire_stack: bool) {
        let _ = self.tx.send(NetCmd::DropItem { entire_stack });
    }

    pub fn send_sign_update(&self, x: i32, y: i32, z: i32, is_front: bool, lines: [String; 4]) {
        let _ = self.tx.send(NetCmd::SignUpdate { x, y, z, is_front, lines });
    }

    pub fn send_rename_item(&self, name: String) {
        let _ = self.tx.send(NetCmd::RenameItem(name));
    }

    pub fn send_move_vehicle(&self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) {
        let _ = self.tx.send(NetCmd::MoveVehicle { x, y, z, yaw, pitch });
    }

    pub fn send_player_input(&self, flags: u8) {
        let _ = self.tx.send(NetCmd::PlayerInput(flags));
    }

    pub fn send_pick_item_from_block(&self, x: i32, y: i32, z: i32, include_data: bool) {
        let _ = self.tx.send(NetCmd::PickItemFromBlock { x, y, z, include_data });
    }

    pub fn send_place_recipe(&self, window_id: i32, recipe_id: i32, make_all: bool) {
        let _ = self.tx.send(NetCmd::PlaceRecipe { window_id, recipe_id, make_all });
    }

    pub fn send_enchant_item(&self, window_id: i32, button_id: u8) {
        let _ = self.tx.send(NetCmd::EnchantItem { window_id, button_id });
    }

    pub fn send_container_button_click(&self, window_id: i32, button_id: u8) {
        let _ = self.tx.send(NetCmd::ContainerButtonClick { window_id, button_id });
    }

    pub fn send_select_trade(&self, slot: i32) {
        let _ = self.tx.send(NetCmd::SelectTrade { slot });
    }

    pub fn send_set_beacon(&self, primary_effect: Option<i32>, secondary_effect: Option<i32>) {
        let _ = self.tx.send(NetCmd::SetBeacon { primary_effect, secondary_effect });
    }

    pub fn send_bedrock_form_response(&self, form_id: u32, json_data: String) {
        let _ = self.tx.send(NetCmd::BedrockFormResponse { form_id, json_data });
    }

    pub fn send_bedrock_item_stack_request(&self, req_id: i32, src_slot: u8, dst_slot: u8, count: u8) {
        let _ = self.tx.send(NetCmd::BedrockItemStackRequest { req_id, src_slot, dst_slot, count });
    }

    pub fn send_bedrock_emote(&self, emote_id: String) {
        let _ = self.tx.send(NetCmd::BedrockEmote(emote_id));
    }
}

async fn run_session(
    host: String,
    port: u16,
    username: String,
    protocol_version: Option<i32>,
    initial_cookies: HashMap<String, Vec<u8>>,
    mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
    ev_tx: Sender<NetEvent>,
    cmd_rx: Receiver<NetCmd>,
) -> Result<(), ProtoError> {
    let negotiated_proto = match protocol_version {
        Some(v) => v,
        None => detect_server_protocol(&host, port, JAVA_LATEST_PROTOCOL, Duration::from_secs(3)).await,
    };

    let mut conn = VanillaClientConn::connect_with_session(
        &host,
        port,
        negotiated_proto,
        &username,
        mojang_session,
        Duration::from_secs(5),
    )
    .await?;
    if !initial_cookies.is_empty() {
        conn.set_initial_cookies(initial_cookies);
    }
    conn.complete_login_to_play(Duration::from_secs(10)).await?;
    let _ = conn.send_client_brand("rustcraft").await;
    conn.send_player_loaded().await?;
    let chunk_pid = if conn.protocol_version() >= 779 { 0x2F } else { 0x28 };
    let _ = ev_tx.send(NetEvent::Connected {
        protocol_version: conn.protocol_version(),
    });
    let _ = ev_tx.send(NetEvent::RegistrySynced(conn.registry().clone()));
    for pack_ev in conn.take_config_resource_packs() {
        let _ = ev_tx.send(NetEvent::World(pack_ev));
    }

    let mut seq = 1i32;
    let mut section_count = 24usize;
    let mut spawn_teleported = false;
    let mut player_loaded_sent = false;
    let mut last_server_teleport: Option<(f64, f64, f64, std::time::Instant)> = None;
    loop {
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => match cmd {
                    NetCmd::MoveLook { x, y, z, yaw, pitch, on_ground } => {
                        let stale_pre_tp = last_server_teleport.is_some_and(|(tx, ty, tz, at)| {
                            at.elapsed() < Duration::from_millis(800)
                                && ((x - tx).powi(2) + (y - ty).powi(2) + (z - tz).powi(2)) > 256.0
                        });
                        if spawn_teleported
                            && !stale_pre_tp
                            && x.is_finite()
                            && y.is_finite()
                            && z.is_finite()
                            && yaw.is_finite()
                            && pitch.is_finite()
                        {
                            conn.send_player_move_look(x, y, z, yaw, pitch, on_ground).await?;
                            conn.send_client_tick_end().await?;
                        }
                    }
                    NetCmd::Dig { x, y, z, face } => {
                        conn.send_player_dig(0, x, y, z, face, seq).await?;
                        conn.send_player_dig(2, x, y, z, face, seq + 1).await?;
                        seq = seq.wrapping_add(2);
                    }
                    NetCmd::DigAction { status, x, y, z, face } => {
                        conn.send_player_dig(status, x, y, z, face, seq).await?;
                        seq = seq.wrapping_add(1);
                    }
                    NetCmd::ReleaseUseItem => {
                        conn.send_release_use_item().await?;
                    }
                    NetCmd::Place { x, y, z, face } => {
                        conn.send_use_item_on(x, y, z, face, seq).await?;
                        seq = seq.wrapping_add(1);
                    }
                    NetCmd::Chat(msg) => {
                        conn.send_chat_message(&msg).await?;
                    }
                    NetCmd::Command(cmd) => {
                        conn.send_chat_command(&cmd).await?;
                    }
                    NetCmd::HeldSlot(slot) => {
                        conn.send_set_carried_item(slot).await?;
                    }
                    NetCmd::Swing { main_hand } => {
                        conn.send_swing(main_hand).await?;
                    }
                    NetCmd::InteractEntity { entity_id, attack, sneaking } => {
                        conn.send_interact_entity(entity_id, attack, sneaking).await?;
                    }
                    NetCmd::PlayerCommand { entity_id, action_id } => {
                        conn.send_player_command(entity_id, action_id).await?;
                    }
                    NetCmd::Respawn => {
                        conn.send_client_command(0).await?;
                    }
                    NetCmd::SwapOffhand => {
                        conn.send_swap_offhand().await?;
                    }
                    NetCmd::ContainerClick { window_id, state_id, slot, button, mode } => {
                        conn.send_container_click(window_id, state_id, slot, button, mode).await?;
                    }
                    NetCmd::ContainerClose { window_id } => {
                        conn.send_container_close(window_id).await?;
                    }
                    NetCmd::CommandSuggest { id, text } => { conn.send_command_suggestion_request(id, &text).await?; }
                    NetCmd::ResourcePackResponse { uuid, result } => { conn.send_resource_pack_response(uuid, result).await?; }
                    NetCmd::CustomPayload { channel, data } => { conn.send_custom_payload(&channel, &data).await?; }
                    NetCmd::CookieResponse { key, payload } => { conn.send_cookie_response(&key, payload.as_deref()).await?; }
                    NetCmd::PlayerAbilities { flying } => { conn.send_player_abilities(flying).await?; }
                    NetCmd::UseItem { hand, yaw, pitch } => { conn.send_use_item(hand, seq, yaw, pitch).await?; seq = seq.wrapping_add(1); }
                    NetCmd::DropItem { entire_stack } => { conn.send_drop_item(entire_stack).await?; }
                    NetCmd::SignUpdate { x, y, z, is_front, lines } => { conn.send_sign_update(x, y, z, is_front, [&lines[0], &lines[1], &lines[2], &lines[3]]).await?; }
                    NetCmd::RenameItem(name) => { conn.send_rename_item(&name).await?; }
                    NetCmd::MoveVehicle { x, y, z, yaw, pitch } => { conn.send_move_vehicle(x, y, z, yaw, pitch).await?; }
                    NetCmd::PlayerInput(flags) => { conn.send_player_input(flags).await?; }
                    NetCmd::PickItemFromBlock { x, y, z, include_data } => { conn.send_pick_item_from_block(x, y, z, include_data).await?; }
                    NetCmd::PlaceRecipe { window_id, recipe_id, make_all } => { conn.send_place_recipe(window_id, recipe_id, make_all).await?; }
                    NetCmd::EnchantItem { window_id, button_id } => { conn.send_enchant_item(window_id, button_id).await?; }
                    NetCmd::ContainerButtonClick { window_id, button_id } => { conn.send_container_button_click(window_id, button_id).await?; }
                    NetCmd::SelectTrade { slot } => { conn.send_select_trade(slot).await?; }
                    NetCmd::SetBeacon { primary_effect, secondary_effect } => { conn.send_set_beacon(primary_effect, secondary_effect).await?; }
                    NetCmd::BedrockFormResponse { .. } | NetCmd::BedrockItemStackRequest { .. } | NetCmd::BedrockEmote(_) => {}
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }

        match tokio::time::timeout(Duration::from_millis(16), conn.recv_packet()).await {
            Ok(Ok((pid, body))) => match pid {
                p if p == chunk_pid => {
                    let alt = if section_count == 24 { 16 } else { 24 };
                    if let Ok(chunk) = conn
                        .parse_chunk_packet(&body, section_count)
                        .or_else(|_| conn.parse_chunk_packet(&body, alt))
                    {
                        section_count = chunk.sections.len();
                        let _ = ev_tx.send(NetEvent::ChunkLoaded(chunk));
                    }
                }
                0x09 => {
                    if let Ok(ev) = VanillaClientConn::parse_block_update(&body) {
                        let _ = ev_tx.send(NetEvent::World(ev));
                    }
                }
                other => {
                    if let Some(ev) = conn.parse_play_packet(other, &body)? {
                        match &ev {
                            WorldEvent::KeepAlive { id } => {
                                conn.send_keep_alive(*id).await?;
                            }
                            WorldEvent::ChunkBatchFinished { .. } => {
                                conn.send_chunk_batch_received(20.0).await?;
                            }
                            WorldEvent::Teleport { x, y, z, yaw, pitch, teleport_id } => {
                                conn.send_confirm_teleport_pos(*teleport_id, *x, *y, *z, *yaw, *pitch).await?;
                                last_server_teleport = Some((*x, *y, *z, std::time::Instant::now()));
                                spawn_teleported = true;
                                if !player_loaded_sent {
                                    conn.send_player_loaded().await?;
                                    player_loaded_sent = true;
                                }
                            }
                            WorldEvent::ResourcePackPush { uuid, .. } => {
                                // Only acknowledge ACCEPTED (3) here; real SUCCESSFULLY_LOADED (0) /
                                // FAILED_DOWNLOAD (2) / FAILED_RELOAD (6) is sent after NetCache finishes.
                                let _ = conn.send_resource_pack_response(*uuid, 3).await;
                            }
                            WorldEvent::StoreCookie { key, payload } => {
                                conn.store_cookie(key.clone(), payload.clone());
                            }
                            WorldEvent::DimensionRespawn { dimension_name } => {
                                let low = dimension_name.to_ascii_lowercase();
                                section_count = if low.contains("nether") || low.contains("end") { 16 } else { 24 };
                            }
                            WorldEvent::Disconnect { .. } => {
                                let _ = ev_tx.send(NetEvent::World(ev));
                                return Ok(());
                            }
                            _ => {}
                        }
                        let _ = ev_tx.send(NetEvent::World(ev));
                    }
                }
            },
            Ok(Err(e)) => return Err(e),
            Err(_) => {}
        }
    }
}

async fn run_bedrock_session(
    host: String,
    port: u16,
    username: String,
    protocol_version: Option<i32>,
    ev_tx: Sender<NetEvent>,
    cmd_rx: Receiver<NetCmd>,
) -> Result<(), ProtoError> {
    // Prefer NetherNet HTTP + WebRTC transport for BDS 1.26.60+ / 1.26.71 (protocol 2259),
    // falling back to legacy RakNet UDP if the HTTP signaling probe does not respond.
    if let Some(nn_proto) = probe_nethernet_http(&host, port, Duration::from_secs(2)).await {
        let target_proto = protocol_version.unwrap_or(nn_proto);
        return run_nethernet_session(host, port, username, target_proto, ev_tx, cmd_rx).await;
    }

    let negotiated_proto = match protocol_version {
        Some(v) => v,
        None => match ping_bedrock_server(&host, port, Duration::from_secs(3)).await {
            Ok(info) => info.protocol_version,
            Err(_) => BEDROCK_LATEST_PROTOCOL,
        },
    };

    let mut conn = BedrockClientConn::connect_offline(
        &host,
        port,
        negotiated_proto,
        &username,
        Duration::from_secs(8),
    )
    .await?;
    let _ = ev_tx.send(NetEvent::Connected {
        protocol_version: conn.protocol_version(),
    });

    loop {
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => match cmd {
                    NetCmd::MoveLook { x, y, z, yaw, pitch, on_ground } => {
                        conn.send_player_auth_input(x, y, z, yaw, pitch, 0).await?;
                        let _ = conn.send_move_player(x, y, z, yaw, pitch, on_ground).await;
                    }
                    NetCmd::BedrockFormResponse { form_id, json_data } => {
                        conn.send_modal_form_response(form_id, &json_data).await?;
                    }
                    NetCmd::BedrockItemStackRequest { req_id, src_slot, dst_slot, count } => {
                        conn.send_item_stack_request(req_id, src_slot, dst_slot, count).await?;
                    }
                    NetCmd::BedrockEmote(emote_id) => {
                        conn.send_emote(&emote_id).await?;
                    }
                    NetCmd::Chat(msg) | NetCmd::Command(msg) => {
                        conn.send_chat_message(&username, &msg).await?;
                    }
                    NetCmd::Swing { .. } => {
                        conn.send_swing().await?;
                    }
                    NetCmd::HeldSlot(slot) => {
                        conn.send_player_hotbar(slot.min(8) as u8).await?;
                    }
                    NetCmd::Dig { x, y, z, face } => {
                        conn.send_player_action(0, x, y, z, face as i32).await?;
                        conn.send_player_action(2, x, y, z, face as i32).await?;
                    }
                    NetCmd::ContainerClose { window_id } => {
                        conn.send_container_close(window_id as u8).await?;
                    }
                    NetCmd::Respawn => {
                        conn.send_respawn().await?;
                    }
                    NetCmd::PlayerCommand { action_id, .. } => {
                        let be_action = match action_id {
                            0 => 11, // StartSneak
                            1 => 12, // StopSneak
                            3 => 9,  // StartSprint
                            4 => 10, // StopSprint
                            8 => 15, // StartGlide (Elytra)
                            _ => -1,
                        };
                        if be_action >= 0 {
                            conn.send_player_action(be_action, 0, 0, 0, 0).await?;
                        }
                    }
                    _ => {}
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }

        match tokio::time::timeout(Duration::from_millis(16), conn.recv_game_packets()).await {
            Ok(Ok(packets)) => {
                for (pid, body) in packets {
                    if conn.handle_resource_pack_handshake(pid).await? {
                        continue;
                    }
                    if pid == 0x3A {
                        if let Ok(chunk) = rc_proto::bedrock_chunk::decode_bedrock_level_chunk(&body) {
                            if !chunk.sections.is_empty() {
                                let _ = ev_tx.send(NetEvent::ChunkLoaded(chunk));
                            }
                        }
                        continue;
                    }
                    if let Some(ev) = conn.parse_bedrock_event(pid, &body)? {
                        let is_dc = matches!(ev, WorldEvent::Disconnect { .. });
                        let _ = ev_tx.send(NetEvent::World(ev));
                        if is_dc {
                            return Ok(());
                        }
                    }
                }
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => {}
        }
    }
}


async fn run_nethernet_session(
    host: String,
    port: u16,
    username: String,
    protocol_version: i32,
    ev_tx: Sender<NetEvent>,
    cmd_rx: Receiver<NetCmd>,
) -> Result<(), ProtoError> {
    let mut conn = NetherNetClientConn::connect_offline(
        &host,
        port,
        protocol_version,
        &username,
        Duration::from_secs(10),
    )
    .await?;
    let join = conn.complete_join(8, Duration::from_secs(20)).await?;
    let _ = ev_tx.send(NetEvent::Connected { protocol_version });
    let _ = ev_tx.send(NetEvent::World(WorldEvent::Teleport {
        x: join.spawn_pos[0] as f64,
        y: join.spawn_pos[1] as f64,
        z: join.spawn_pos[2] as f64,
        yaw: join.yaw,
        pitch: join.pitch,
        teleport_id: 0,
    }));
    if let Some(hp) = join.health {
        let _ = ev_tx.send(NetEvent::World(WorldEvent::HealthUpdate {
            health: hp,
            food: join.hunger.unwrap_or(20.0) as i32,
            saturation: 5.0,
        }));
    }

    let mut cur_pos = join.spawn_pos;
    let mut cur_yaw = join.yaw;
    let mut cur_pitch = join.pitch;
    let mut cur_input_flags = 0u64;
    let mut cur_dim = join.dimension;
    let mut cur_slot = 0i32;
    let mut last_health = join.health.unwrap_or(20.0);
    let mut last_food = join.hunger.unwrap_or(20.0);
    let mut open_containers: HashMap<u8, u8> = HashMap::new();
    let mut unique_to_runtime: HashMap<i64, u64> = HashMap::new();
    let mut entity_positions: HashMap<u64, [f32; 3]> = HashMap::new();
    let mut inv_cache: HashMap<u8, BedrockItemInstance> = HashMap::new();
    let mut column_sections: HashMap<(i32, i32), Vec<DecodedSection>> = HashMap::new();
    let be_palette = rc_proto::raknet_split::BedrockBlockPalette::default();
    let subchunk_y_offsets: Vec<[i8; 3]> = (-4i8..=19i8).map(|dy| [0, dy, 0]).collect();
    let mut requested_subchunks: HashSet<(i32, i32)> = HashSet::new();
    let spawn_cx = (cur_pos[0].floor() as i32).div_euclid(16);
    let spawn_cz = (cur_pos[2].floor() as i32).div_euclid(16);
    let mut last_chunk: (i32, i32) = (spawn_cx, spawn_cz);
    for dx in -1..=1 {
        for dz in -1..=1 {
            let cx = spawn_cx + dx;
            let cz = spawn_cz + dz;
            if requested_subchunks.insert((cx, cz)) {
                let _ = conn
                    .send_sub_chunk_request(join.dimension, [cx, 0, cz], &subchunk_y_offsets)
                    .await;
            }
        }
    }

    let mut auth_interval = tokio::time::interval(Duration::from_millis(50));
    auth_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        loop {
            let cmd = match cmd_rx.try_recv() {
                Ok(cmd) => cmd,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    conn.close().await;
                    return Ok(());
                }
            };
            match cmd {
                NetCmd::MoveLook { x, y, z, yaw, pitch, .. } => {
                    let next = [x as f32, y as f32, z as f32];
                    let delta = [next[0] - cur_pos[0], next[1] - cur_pos[1], next[2] - cur_pos[2]];
                    cur_pos = next;
                    cur_yaw = yaw;
                    cur_pitch = pitch;
                    let yaw_rad = yaw.to_radians();
                    let move_strafe = delta[0] * yaw_rad.cos() + delta[2] * yaw_rad.sin();
                    let move_forward = -delta[0] * yaw_rad.sin() + delta[2] * yaw_rad.cos();
                    let move_vec = [move_strafe, move_forward];
                    conn.send_player_auth_input(
                        cur_pos,
                        cur_yaw,
                        cur_pitch,
                        move_vec,
                        delta,
                        cur_input_flags,
                    )
                    .await?;
                    let cx = (cur_pos[0].floor() as i32).div_euclid(16);
                    let cz = (cur_pos[2].floor() as i32).div_euclid(16);
                    if (cx, cz) != last_chunk {
                        last_chunk = (cx, cz);
                        for dx in -1..=1 {
                            for dz in -1..=1 {
                                let ncx = cx + dx;
                                let ncz = cz + dz;
                                if requested_subchunks.insert((ncx, ncz)) {
                                    let _ = conn
                                        .send_sub_chunk_request(
                                            cur_dim,
                                            [ncx, 0, ncz],
                                            &subchunk_y_offsets,
                                        )
                                        .await;
                                }
                            }
                        }
                    }
                }
                NetCmd::Chat(msg) | NetCmd::Command(msg) => {
                    conn.send_text_chat(&username, &msg).await?;
                }
                NetCmd::Swing { .. } => {
                    conn.send_animate_swing().await?;
                }
                NetCmd::HeldSlot(slot) => {
                    cur_slot = slot.min(8) as i32;
                    let held_raw = inv_cache
                        .get(&(cur_slot as u8))
                        .map(encode_item_instance)
                        .unwrap_or_else(|| vec![0u8; 8]);
                    conn.send_mob_equipment(cur_slot as u8, &held_raw).await?;
                }
                NetCmd::Place { x, y, z, face } => {
                    let face_u8 = face.clamp(0, 255) as u8;
                    let held_raw = inv_cache
                        .get(&(cur_slot as u8))
                        .map(encode_item_instance)
                        .unwrap_or_else(|| vec![0u8; 8]);
                    conn.send_use_item_on_block(
                        0,
                        [x, y, z],
                        face_u8,
                        cur_slot,
                        &held_raw,
                        cur_pos,
                        [0.5, 0.5, 0.5],
                        0,
                    )
                    .await?;
                    conn.send_player_auth_input_click_block(
                        cur_pos,
                        cur_yaw,
                        cur_pitch,
                        [x, y, z],
                        face_u8,
                        cur_slot,
                        &held_raw,
                        [0.5, 0.5, 0.5],
                        0,
                    )
                    .await?;
                }
                NetCmd::UseItem { .. } => {
                    let held_raw = inv_cache
                        .get(&(cur_slot as u8))
                        .map(encode_item_instance)
                        .unwrap_or_else(|| vec![0u8; 8]);
                    conn.send_use_item_on_block(
                        1,
                        [
                            cur_pos[0].floor() as i32,
                            cur_pos[1].floor() as i32,
                            cur_pos[2].floor() as i32,
                        ],
                        255,
                        cur_slot,
                        &held_raw,
                        cur_pos,
                        [0.0, 0.0, 0.0],
                        0,
                    )
                    .await?;
                }
                NetCmd::ReleaseUseItem => {
                    let held_raw = inv_cache
                        .get(&(cur_slot as u8))
                        .map(encode_item_instance)
                        .unwrap_or_else(|| vec![0u8; 8]);
                    conn.send_release_item(cur_slot, &held_raw, cur_pos).await?;
                }
                NetCmd::PlayerCommand { action_id, .. } => match action_id {
                    0 => cur_input_flags |= (1u64 << 12) | (1u64 << 25), // StartSneak
                    1 => cur_input_flags &= !((1u64 << 12) | (1u64 << 25)), // StopSneak
                    3 => cur_input_flags |= 1u64 << 26, // StartSprint
                    4 => cur_input_flags &= !(1u64 << 26), // StopSprint
                    8 => cur_input_flags |= 1u64 << 31, // StartGlide (Elytra)
                    _ => {}
                },
                NetCmd::Dig { x, y, z, face } => {
                    let actions = [
                        (0, [x, y, z], face as i32),  // StartBreak
                        (26, [x, y, z], face as i32), // PredictDestroyBlock
                        (2, [x, y, z], face as i32),  // StopBreak
                    ];
                    conn.send_player_auth_input_block_actions(cur_pos, cur_yaw, cur_pitch, &actions).await?;
                }
                NetCmd::DigAction { status, x, y, z, face } => {
                    let be_act = match status {
                        0 => 0,  // StartBreak
                        1 => 1,  // AbortBreak
                        2 => 26, // PredictDestroyBlock
                        _ => 2,  // StopBreak
                    };
                    conn.send_player_auth_input_block_actions(cur_pos, cur_yaw, cur_pitch, &[(be_act, [x, y, z], face as i32)]).await?;
                }
                NetCmd::InteractEntity { entity_id, attack, .. } => {
                    let rid = entity_id.max(0) as u64;
                    let _ = conn.send_interact_mouse_over(rid, [0.0, 1.0, 0.0]).await;
                    if attack {
                        conn.send_attack_entity(rid, cur_slot, cur_pos, [0.0, 1.0, 0.0]).await?;
                        let _ = conn.send_animate_swing().await;
                    } else {
                        let held_raw = inv_cache
                            .get(&(cur_slot as u8))
                            .map(encode_item_instance)
                            .unwrap_or_else(|| vec![0u8; 8]);
                        conn.send_interact_entity_with_item(rid, cur_slot, &held_raw, cur_pos, [0.0, 1.0, 0.0]).await?;
                    }
                }
                NetCmd::ContainerClose { window_id } => {
                    let wid = window_id as u8;
                    let ctype = open_containers.remove(&wid).unwrap_or(0);
                    let _ = conn.send_container_close(wid, ctype).await;
                }
                NetCmd::Respawn => {
                    let _ = conn.send_player_action(7, [0, 0, 0], [0, 0, 0], 0).await;
                    conn.send_respawn(cur_pos).await?;
                }
                _ => {}
            }
        }

        let packets = tokio::select! {
            _ = auth_interval.tick() => {
                conn.send_player_auth_input(
                    cur_pos,
                    cur_yaw,
                    cur_pitch,
                    [0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    cur_input_flags,
                )
                .await?;
                continue;
            }
            res = tokio::time::timeout(Duration::from_millis(16), conn.recv_game_packets()) => {
                match res {
                    Ok(Ok(pkts)) => pkts,
                    Ok(Err(e)) => return Err(e),
                    Err(_) => continue,
                }
            }
        };

        for (pid, body) in packets {
            match pid {
                0x3A => {
                    if let Ok(mut chunk) = rc_proto::bedrock_chunk::decode_bedrock_level_chunk(&body) {
                        if !chunk.sections.is_empty() {
                            for sec in &mut chunk.sections {
                                for st in &mut sec.states {
                                    *st = if *st == 0 || *st == 0xDBF4_4120 || *st == 19888 {
                                        0
                                    } else {
                                        be_palette.map(*st)
                                    };
                                }
                            }
                            column_sections.insert(
                                (chunk.chunk_x, chunk.chunk_z),
                                chunk.sections.clone(),
                            );
                            let _ = ev_tx.send(NetEvent::ChunkLoaded(chunk));
                        } else if requested_subchunks.insert((chunk.chunk_x, chunk.chunk_z)) {
                            let _ = conn
                                .send_sub_chunk_request(
                                    cur_dim,
                                    [chunk.chunk_x, 0, chunk.chunk_z],
                                    &subchunk_y_offsets,
                                )
                                .await;
                        }
                    }
                }
                0xAE => {
                    if let Some((_dim, center, entries)) = parse_sub_chunk_response(&body) {
                        let mut touched_cols: HashSet<(i32, i32)> = HashSet::new();
                        for (off, result, payload) in entries {
                            if result != 1 || payload.is_empty() {
                                continue;
                            }
                            let cx = center[0] + off[0] as i32;
                            let sy = center[1] + off[1] as i32;
                            let cz = center[2] + off[2] as i32;
                            let idx = sy + 4; // min_section_y = -4
                            if !(0..24).contains(&idx) {
                                continue;
                            }
                            if let Ok(mut secs) =
                                rc_proto::bedrock_chunk::decode_bedrock_subchunks(&payload, 1)
                            {
                                if let Some(mut sec) = secs.pop() {
                                    for st in &mut sec.states {
                                        *st = if *st == 0 || *st == 0xDBF4_4120 || *st == 19888 {
                                            0
                                        } else {
                                            be_palette.map(*st)
                                        };
                                    }
                                    let col = column_sections.entry((cx, cz)).or_insert_with(|| {
                                        (0..24)
                                            .map(|_| DecodedSection {
                                                block_count: 0,
                                                states: Vec::new(),
                                                primary_biome: None,
                                            })
                                            .collect()
                                    });
                                    col[idx as usize] = sec;
                                    touched_cols.insert((cx, cz));
                                }
                            }
                        }
                        for (chunk_x, chunk_z) in touched_cols {
                            if let Some(col) = column_sections.get(&(chunk_x, chunk_z)) {
                                let _ = ev_tx.send(NetEvent::ChunkLoaded(DecodedChunk {
                                    chunk_x,
                                    chunk_z,
                                    sections: col.clone(),
                                }));
                            }
                        }
                    }
                }
                0x31 => {
                    if let Some((window_id, items)) = parse_inventory_content(&body) {
                        for (i, item) in items.into_iter().enumerate() {
                            let slot_u8 = i.min(255) as u8;
                            let changed = if window_id == 0 {
                                inv_cache.insert(slot_u8, item) != Some(item)
                            } else {
                                true
                            };
                            if changed || item.count > 0 {
                                let ui_slot = if window_id == 0 && i < 9 {
                                    (i + 36) as i16
                                } else {
                                    i as i16
                                };
                                let _ = ev_tx.send(NetEvent::World(WorldEvent::ContainerSetSlot {
                                    window_id: window_id as i32,
                                    state_id: 0,
                                    slot: ui_slot,
                                    item_count: item.count as i32,
                                    item_id: item.network_id as i32,
                                }));
                            }
                        }
                    }
                }
                0x32 => {
                    if let Some((window_id, slot, item)) = parse_inventory_slot(&body) {
                        let slot_u8 = slot.min(255) as u8;
                        let changed = if window_id == 0 {
                            inv_cache.insert(slot_u8, item) != Some(item)
                        } else {
                            true
                        };
                        if changed || item.count > 0 {
                            let ui_slot = if window_id == 0 && slot < 9 {
                                (slot + 36) as i16
                            } else {
                                slot as i16
                            };
                            let _ = ev_tx.send(NetEvent::World(WorldEvent::ContainerSetSlot {
                                window_id: window_id as i32,
                                state_id: 0,
                                slot: ui_slot,
                                item_count: item.count as i32,
                                item_id: item.network_id as i32,
                            }));
                        }
                    }
                }
                0x1D => {
                    if let Some((rid, hp, food, tick)) =
                        parse_update_attributes_vitals_with_tick(&body)
                    {
                        if let Some(t) = tick {
                            if t > conn.auth_tick {
                                conn.auth_tick = t;
                            }
                        }
                        if rid == join.entity_runtime_id && (hp.is_some() || food.is_some()) {
                            if let Some(h) = hp {
                                last_health = h;
                            }
                            if let Some(f) = food {
                                last_food = f;
                            }
                            let _ = ev_tx.send(NetEvent::World(WorldEvent::HealthUpdate {
                                health: last_health,
                                food: last_food as i32,
                                saturation: 5.0,
                            }));
                        }
                    }
                }
                0x09 => {
                    if let Some(message) = parse_text_chat(&body) {
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::Chat { message }));
                    }
                }
                0x15 => {
                    if let Some(([x, y, z], rid, _flags, layer)) = parse_update_block(&body) {
                        if layer == 0 {
                            let norm = if rid == 0 || rid == 0xDBF4_4120 || rid == 19888 {
                                0
                            } else {
                                be_palette.map(rid)
                            };
                            let _ = ev_tx.send(NetEvent::World(WorldEvent::BlockChanged {
                                x,
                                y,
                                z,
                                state_id: norm,
                            }));
                        }
                    }
                }
                0x3D => {
                    if let Some((dim, dpos, _respawn, loading_id)) = parse_change_dimension_full(&body) {
                        cur_dim = dim;
                        cur_pos = dpos;
                        requested_subchunks.clear();
                        column_sections.clear();
                        let _ = conn.send_server_bound_loading_screen(1, loading_id).await;
                        let _ = conn.send_player_action(14, [0, 0, 0], [0, 0, 0], 0).await;
                        let _ = conn.send_server_bound_loading_screen(2, loading_id).await;
                        let _ = conn
                            .send_player_auth_input(
                                dpos,
                                cur_yaw,
                                cur_pitch,
                                [0.0, 0.0],
                                [0.0, 0.0, 0.0],
                                cur_input_flags,
                            )
                            .await;
                        let dcx = (dpos[0].floor() as i32).div_euclid(16);
                        let dcz = (dpos[2].floor() as i32).div_euclid(16);
                        last_chunk = (dcx, dcz);
                        for dx in -1..=1 {
                            for dz in -1..=1 {
                                let ncx = dcx + dx;
                                let ncz = dcz + dz;
                                if requested_subchunks.insert((ncx, ncz)) {
                                    let _ = conn
                                        .send_sub_chunk_request(
                                            cur_dim,
                                            [ncx, 0, ncz],
                                            &subchunk_y_offsets,
                                        )
                                        .await;
                                }
                            }
                        }
                        let dim_name = match dim {
                            1 => "minecraft:the_nether",
                            2 => "minecraft:the_end",
                            _ => "minecraft:overworld",
                        };
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::DimensionRespawn {
                            dimension_name: dim_name.to_owned(),
                        }));
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::Teleport {
                            x: dpos[0] as f64,
                            y: dpos[1] as f64,
                            z: dpos[2] as f64,
                            yaw: cur_yaw,
                            pitch: cur_pitch,
                            teleport_id: 0,
                        }));
                    }
                }
                0x2D => {
                    if let Some((rpos, state, _rid)) = parse_respawn(&body) {
                        if state == 1 {
                            cur_pos = rpos;
                            let _ = ev_tx.send(NetEvent::World(WorldEvent::Teleport {
                                x: rpos[0] as f64,
                                y: rpos[1] as f64,
                                z: rpos[2] as f64,
                                yaw: cur_yaw,
                                pitch: cur_pitch,
                                teleport_id: 0,
                            }));
                        }
                    }
                }
                0x4A => {
                    if let Some(be) = parse_boss_event(&body) {
                        let mut uuid = [0u8; 16];
                        uuid[..8].copy_from_slice(&be.boss_unique_id.to_be_bytes());
                        let action = match be.event_type {
                            0 => BossBarAction::Add {
                                title: be.title,
                                health: be.health_pct.clamp(0.0, 1.0),
                                color: 0,
                                division: 0,
                            },
                            2 => BossBarAction::Remove,
                            4 => BossBarAction::UpdateHealth {
                                health: be.health_pct.clamp(0.0, 1.0),
                            },
                            5 => BossBarAction::UpdateTitle { title: be.title },
                            _ => BossBarAction::UpdateHealth {
                                health: be.health_pct.clamp(0.0, 1.0),
                            },
                        };
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::BossBar { uuid, action }));
                    }
                }
                0x2E => {
                    if let Some((wid, ctype, _pos, _eid)) = parse_container_open(&body) {
                        open_containers.insert(wid, ctype);
                        let title = match ctype {
                            0 => "Chest",
                            1 => "Crafting Table",
                            2 => "Furnace",
                            3 => "Enchanting Table",
                            5 => "Anvil",
                            15 => "Trading",
                            33 => "Smithing Table",
                            _ => "Container",
                        };
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::ContainerOpen {
                            window_id: wid as i32,
                            window_type: ctype as i32,
                            title: title.to_owned(),
                        }));
                    }
                }
                0x2F => {
                    if let Some(&wid) = body.first() {
                        open_containers.remove(&wid);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::ContainerClose {
                            window_id: wid as i32,
                        }));
                    }
                }
                0x50 => {
                    if let Some((wid, wtype, _tier, name, _nbt_len)) = parse_update_trade(&body) {
                        open_containers.insert(wid, wtype);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::ContainerOpen {
                            window_id: wid as i32,
                            window_type: wtype as i32,
                            title: name,
                        }));
                    }
                }
                0x19 => {
                    if let Some((event, pos, data)) = parse_level_event(&body) {
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::LevelEvent {
                            event,
                            x: pos[0].floor() as i32,
                            y: pos[1].floor() as i32,
                            z: pos[2].floor() as i32,
                            data,
                        }));
                    }
                }
                0x1B => {
                    if let Some((rid, status)) = parse_entity_event(&body) {
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::EntityEvent {
                            id: rid as i32,
                            status,
                        }));
                    }
                }
                0x0A => {
                    if let Some(t) = parse_set_time(&body) {
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::TimeUpdate {
                            world_age: t as i64,
                            time_of_day: (t as i64).rem_euclid(24000),
                        }));
                    }
                }
                0x0D => {
                    if let Some(a) = parse_add_actor(&body) {
                        unique_to_runtime.insert(a.unique_id, a.runtime_id);
                        entity_positions.insert(a.runtime_id, a.pos);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::EntitySpawn {
                            id: a.runtime_id as i32,
                            entity_type: 0,
                            x: a.pos[0] as f64,
                            y: a.pos[1] as f64,
                            z: a.pos[2] as f64,
                        }));
                    }
                }
                0x12 => {
                    if let Some((rid, _flags, pos, _rot)) = parse_move_actor_absolute(&body) {
                        entity_positions.insert(rid, pos);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::EntityMove {
                            id: rid as i32,
                            x: pos[0] as f64,
                            y: pos[1] as f64,
                            z: pos[2] as f64,
                        }));
                    }
                }
                0x6F => {
                    if let Some((rid, [ox, oy, oz], _on_ground)) = parse_move_actor_delta(&body) {
                        if ox.is_some() || oy.is_some() || oz.is_some() {
                            let pos = entity_positions.entry(rid).or_insert([0.0, 0.0, 0.0]);
                            if let Some(x) = ox {
                                pos[0] = x;
                            }
                            if let Some(y) = oy {
                                pos[1] = y;
                            }
                            if let Some(z) = oz {
                                pos[2] = z;
                            }
                            let _ = ev_tx.send(NetEvent::World(WorldEvent::EntityMove {
                                id: rid as i32,
                                x: pos[0] as f64,
                                y: pos[1] as f64,
                                z: pos[2] as f64,
                            }));
                        }
                    }
                }
                0x0E => {
                    if let Some(uid) = parse_remove_entity(&body) {
                        let rid = unique_to_runtime.remove(&uid).unwrap_or(uid as u64);
                        entity_positions.remove(&rid);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::EntityRemove {
                            ids: vec![rid as i32],
                        }));
                    }
                }
                0x05 => {
                    let reason = String::from_utf8_lossy(&body).to_string();
                    let _ = ev_tx.send(NetEvent::World(WorldEvent::Disconnect { reason }));
                    return Ok(());
                }
                _ => {}
            }
        }
    }
}

/// Apply a decoded vanilla chunk column into `rc-world` using the active `BlockRegistry`
/// (min section y = -4 for modern overworld).
pub fn apply_chunk_to_world(
    world: &mut World,
    registry: &BlockRegistry,
    chunk: &DecodedChunk,
    min_section_y: i32,
) -> Vec<SectionPos> {
    let mut touched = Vec::with_capacity(chunk.sections.len());
    for (idx, sec) in chunk.sections.iter().enumerate() {
        let sy = min_section_y + idx as i32;
        let sp = SectionPos::new(chunk.chunk_x, sy, chunk.chunk_z);
        if sec.block_count <= 0 {
            world.insert_section(sp, ChunkSection::empty());
            touched.push(sp);
            continue;
        }
        let mut out = ChunkSection::empty();
        for y in 0..SECTION_SIZE {
            for z in 0..SECTION_SIZE {
                for x in 0..SECTION_SIZE {
                    let raw_id = sec.states[(y << 8) | (z << 4) | x];
                    if raw_id != 0 {
                        let mapped = registry.map_protocol_state(raw_id);
                        out.set(x, y, z, mapped);
                    }
                }
            }
        }
        world.insert_section(sp, out);
        touched.push(sp);
    }
    touched
}
