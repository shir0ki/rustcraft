//! Non-blocking bridge between the async `tokio` vanilla backend connection
//! and the high-FPS `wgpu` frontend render thread.

use std::collections::HashMap;
#[cfg(feature = "bedrock-experimental")]
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SendError, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::Duration;

#[cfg(feature = "bedrock-experimental")]
use rc_proto::bedrock::{BedrockClientConn, ping_bedrock_server};
use rc_proto::chunk::DecodedChunk;
#[cfg(feature = "bedrock-experimental")]
use rc_proto::chunk::DecodedSection;
use rc_proto::conn::VanillaClientConn;
#[cfg(feature = "bedrock-experimental")]
use rc_proto::nethernet::{
    BedrockItemInstance, NetherNetClientConn, encode_item_instance, parse_add_actor,
    parse_boss_event, parse_change_dimension_full, parse_container_open, parse_entity_event,
    parse_inventory_content, parse_inventory_slot, parse_level_event, parse_move_actor_absolute,
    parse_move_actor_delta, parse_remove_entity, parse_respawn, parse_set_time,
    parse_sub_chunk_response, parse_text_chat, parse_update_attributes_vitals_with_tick,
    parse_update_block, parse_update_trade, probe_nethernet_http,
};
#[cfg(feature = "bedrock-experimental")]
use rc_proto::{BEDROCK_LATEST_PROTOCOL, BossBarAction};
use rc_proto::{
    JAVA_LATEST_PROTOCOL, ProtoError, ServerEdition, WorldEvent, detect_server_protocol,
};
use rc_world::{BlockRegistry, ChunkSection, SECTION_SIZE, SectionPos, World};

/// Incoming world deltas pushed from the network thread to the renderer.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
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
        horizontal_collision: bool,
    },
    Dig {
        x: i32,
        y: i32,
        z: i32,
        face: u8,
        seq: i32,
    },
    DigAction {
        status: i32,
        x: i32,
        y: i32,
        z: i32,
        face: u8,
        seq: i32,
    },
    ReleaseUseItem,
    Place {
        x: i32,
        y: i32,
        z: i32,
        face: i32,
        seq: i32,
    },
    Chat(String),
    Command(String),
    HeldSlot(u16),
    Swing {
        main_hand: bool,
    },
    InteractEntity {
        entity_id: i32,
        attack: bool,
        sneaking: bool,
    },
    PlayerCommand {
        entity_id: i32,
        action_id: i32,
    },
    Respawn,
    SwapOffhand,
    ClientInformation(rc_proto::ClientInfoSettings),
    ContainerClick {
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
    },
    ContainerClickEx {
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
        changed_slots: Vec<(i16, Option<rc_proto::play_send::HashedStack>)>,
        carried: Option<rc_proto::play_send::HashedStack>,
    },
    RecipeBookChangeSettings {
        book_id: i32,
        open: bool,
        filtered: bool,
    },
    ContainerClose {
        window_id: i32,
    },
    CommandSuggest {
        id: i32,
        text: String,
    },
    ResourcePackResponse {
        uuid: [u8; 16],
        result: i32,
    },
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    CookieResponse {
        key: String,
        payload: Option<Vec<u8>>,
    },
    PlayerAbilities {
        flying: bool,
    },
    UseItem {
        hand: i32,
        yaw: f32,
        pitch: f32,
        seq: i32,
    },
    DropItem {
        entire_stack: bool,
    },
    SignUpdate {
        x: i32,
        y: i32,
        z: i32,
        is_front: bool,
        lines: [String; 4],
    },
    SetCommandBlock {
        x: i32,
        y: i32,
        z: i32,
        command: String,
        mode: i32,
        track_output: bool,
        conditional: bool,
        always_active: bool,
    },
    SetStructureBlock(rc_proto::play_send::StructureBlockUpdate),
    EditBook {
        slot: i32,
        pages: Vec<String>,
        title: Option<String>,
    },
    RenameItem(String),
    MoveVehicle {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    },
    PaddleBoat {
        left: bool,
        right: bool,
    },
    PlayerInput(u8),
    PlayerCommandJump {
        entity_id: i32,
        action_id: i32,
        jump_boost: i32,
    },
    PickItemFromBlock {
        x: i32,
        y: i32,
        z: i32,
        include_data: bool,
    },
    PlaceRecipe {
        window_id: i32,
        recipe_id: i32,
        make_all: bool,
    },
    EnchantItem {
        window_id: i32,
        button_id: u8,
    },
    ContainerButtonClick {
        window_id: i32,
        button_id: u8,
    },
    SelectTrade {
        slot: i32,
    },
    SelectBundleItem {
        slot_id: i32,
        selected_item_index: i32,
    },
    ContainerSlotStateChanged {
        slot_id: i32,
        window_id: i32,
        enabled: bool,
    },
    SetBeacon {
        primary_effect: Option<i32>,
        secondary_effect: Option<i32>,
    },
    #[cfg(feature = "bedrock-experimental")]
    BedrockFormResponse {
        form_id: u32,
        json_data: String,
    },
    #[cfg(feature = "bedrock-experimental")]
    BedrockItemStackRequest {
        req_id: i32,
        src_slot: u8,
        dst_slot: u8,
        count: u8,
    },
    #[cfg(feature = "bedrock-experimental")]
    BedrockEmote(String),
}

const NET_CTRL_CHANNEL_CAP: usize = 4096;
const NET_BULK_CHANNEL_CAP: usize = 512;
const NET_CMD_CHANNEL_CAP: usize = 1024;

/// N08 (v177): Dual-priority bounded event sender splitting control packets (`ctrl`, 100% drained per frame)
/// from bulk world chunks & light updates (`bulk`, frame-budgeted on the main thread).
#[derive(Clone)]
struct NetEventSender {
    ctrl: SyncSender<NetEvent>,
    bulk: SyncSender<NetEvent>,
    rx_pkts: Arc<AtomicU64>,
}

impl NetEventSender {
    #[inline]
    #[allow(clippy::result_large_err)]
    fn send(&self, ev: NetEvent) -> Result<(), SendError<NetEvent>> {
        self.rx_pkts.fetch_add(1, Ordering::Relaxed);
        match ev {
            NetEvent::ChunkLoaded(_) | NetEvent::World(WorldEvent::ChunkLightUpdate { .. }) => {
                // Non-blocking try_send on bulk channel prevents stalling Tokio KeepAlive I/O when main thread pauses.
                match self.bulk.try_send(ev) {
                    Ok(()) => Ok(()),
                    Err(TrySendError::Full(_)) => Ok(()),
                    Err(TrySendError::Disconnected(e)) => Err(SendError(e)),
                }
            }
            other => match self.ctrl.try_send(other) {
                Ok(()) => Ok(()),
                Err(TrySendError::Full(ev)) => {
                    // Only drop transient audio/particle bursts when full; block only for critical state events.
                    if matches!(
                        ev,
                        NetEvent::World(
                            WorldEvent::SoundEffect { .. }
                                | WorldEvent::SoundEntity { .. }
                                | WorldEvent::LevelParticles { .. }
                                | WorldEvent::EntityMoveDelta { .. }
                        )
                    ) {
                        Ok(())
                    } else {
                        self.ctrl.send(ev)
                    }
                }
                Err(TrySendError::Disconnected(e)) => Err(SendError(e)),
            },
        }
    }
}

struct NetCmdSender {
    tx: SyncSender<NetCmd>,
    tx_pkts: Arc<AtomicU64>,
}

impl NetCmdSender {
    #[inline]
    fn send(&self, cmd: NetCmd) -> Result<(), TrySendError<NetCmd>> {
        self.tx_pkts.fetch_add(1, Ordering::Relaxed);
        match self.tx.try_send(cmd) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(cmd)) => {
                log::warn!(
                    "[rc-net] outgoing NetCmd queue full (cap={NET_CMD_CHANNEL_CAP}), applying backpressure drop"
                );
                Err(TrySendError::Full(cmd))
            }
            Err(e) => Err(e),
        }
    }
}

pub struct NetBridge {
    ctrl_rx: Receiver<NetEvent>,
    bulk_rx: Receiver<NetEvent>,
    tx: NetCmdSender,
    rx_pkts: Arc<AtomicU64>,
    tx_pkts: Arc<AtomicU64>,
    seq: AtomicI32,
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
        Self::spawn_with_cookies(
            host,
            port,
            username,
            protocol_version,
            edition,
            HashMap::new(),
        )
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
        Self::spawn_with_intent(
            host,
            port,
            username,
            protocol_version,
            edition,
            initial_cookies,
            mojang_session,
            rc_proto::HandshakeIntent::Login,
        )
    }

    /// N27 (v196): Reconnect to a transfer destination using Handshake Intent `3` carrying `cookie_jar`.
    pub fn spawn_transfer(
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
        mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
    ) -> Self {
        Self::spawn_with_intent(
            host,
            port,
            username,
            protocol_version,
            edition,
            initial_cookies,
            mojang_session,
            rc_proto::HandshakeIntent::Transfer,
        )
    }

    /// N29 (v198): Connect with optional explicit port; when `explicit_port` is `None`,
    /// Java sessions automatically resolve `_minecraft._tcp.<host>` SRV before falling back to 25565.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_with_explicit_port(
        host: String,
        explicit_port: Option<u16>,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
        mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
    ) -> Self {
        Self::spawn_inner(
            host,
            explicit_port,
            username,
            protocol_version,
            edition,
            initial_cookies,
            mojang_session,
            rc_proto::HandshakeIntent::Login,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_with_intent(
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
        mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
        intent: rc_proto::HandshakeIntent,
    ) -> Self {
        Self::spawn_inner(
            host,
            Some(port),
            username,
            protocol_version,
            edition,
            initial_cookies,
            mojang_session,
            intent,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_inner(
        host: String,
        explicit_port: Option<u16>,
        username: String,
        protocol_version: Option<i32>,
        edition: ServerEdition,
        initial_cookies: HashMap<String, Vec<u8>>,
        mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
        intent: rc_proto::HandshakeIntent,
    ) -> Self {
        let (ctrl_tx, ctrl_rx) = mpsc::sync_channel::<NetEvent>(NET_CTRL_CHANNEL_CAP);
        let (bulk_tx, bulk_rx) = mpsc::sync_channel::<NetEvent>(NET_BULK_CHANNEL_CAP);
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<NetCmd>(NET_CMD_CHANNEL_CAP);
        let rx_pkts = Arc::new(AtomicU64::new(0));
        let tx_pkts = Arc::new(AtomicU64::new(0));
        let ev_tx = NetEventSender {
            ctrl: ctrl_tx,
            bulk: bulk_tx,
            rx_pkts: Arc::clone(&rx_pkts),
        };
        let display_port = explicit_port.unwrap_or(if edition == ServerEdition::Bedrock {
            19132
        } else {
            25565
        });
        let target_label = format!("[{}] {host}:{display_port}", edition.badge());
        let diag_target = format!("{host}:{display_port}");

        thread::Builder::new()
            .name("rc-net".to_owned())
            .spawn(move || {
                let ev_tx_guard = ev_tx.clone();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let rt = match tokio::runtime::Runtime::new() {
                        Ok(rt) => rt,
                        Err(e) => {
                            let _ = ev_tx.send(NetEvent::Error(format!("网络运行时初始化失败: {e}")));
                            return;
                        }
                    };
                    let res = match edition {
                        ServerEdition::Java => rt.block_on(run_session(
                            host,
                            explicit_port,
                            username,
                            protocol_version,
                            initial_cookies,
                            mojang_session,
                            intent,
                            ev_tx.clone(),
                            cmd_rx,
                        )),
                        #[cfg(feature = "bedrock-experimental")]
                        ServerEdition::Bedrock => rt.block_on(run_bedrock_session(
                            host,
                            explicit_port.unwrap_or(19132),
                            username,
                            protocol_version,
                            ev_tx.clone(),
                            cmd_rx,
                        )),
                        #[cfg(not(feature = "bedrock-experimental"))]
                        ServerEdition::Bedrock => Err(ProtoError::Io(
                            "Bedrock Edition requires rebuilding with --features bedrock-experimental".to_owned(),
                        )),
                    };
                    if let Err(err) = res {
                        let diag = rc_proto::conn::format_disconnect_diagnostic(&err, &diag_target);
                        let _ = ev_tx.send(NetEvent::Error(diag));
                    }
                }));
                if outcome.is_err() {
                    let _ = ev_tx_guard.send(NetEvent::Error(
                        "网络线程发生未捕获异常，已安全关闭连接".to_owned(),
                    ));
                }
            })
            .expect("spawn rc-net thread");

        Self {
            ctrl_rx,
            bulk_rx,
            tx: NetCmdSender {
                tx: cmd_tx,
                tx_pkts: Arc::clone(&tx_pkts),
            },
            rx_pkts,
            tx_pkts,
            seq: AtomicI32::new(1),
            target_label,
        }
    }

    /// N08 (v177): Receive high-priority control events (movement corrections, chat, entities, damage, containers).
    #[inline]
    pub fn try_recv_ctrl(&self) -> Result<NetEvent, TryRecvError> {
        self.ctrl_rx.try_recv()
    }

    /// N08 (v177): Receive bulk world events (`ChunkLoaded`, `ChunkLightUpdate`) for frame-budgeted mounting.
    #[inline]
    pub fn try_recv_bulk(&self) -> Result<NetEvent, TryRecvError> {
        self.bulk_rx.try_recv()
    }

    /// N09 (v178): Cumulative `(rx_packets, tx_packets)` counters for F3 packet rate telemetry.
    #[inline]
    pub fn packet_totals(&self) -> (u64, u64) {
        (
            self.rx_pkts.load(Ordering::Relaxed),
            self.tx_pkts.load(Ordering::Relaxed),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_move_look(
        &self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
        horizontal_collision: bool,
    ) {
        let _ = self.tx.send(NetCmd::MoveLook {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
            horizontal_collision,
        });
    }

    fn alloc_seq(&self, count: i32) -> i32 {
        let start = self.seq.fetch_add(count, Ordering::Relaxed);
        if start <= 0 {
            self.seq.store(1 + count, Ordering::Relaxed);
            1
        } else {
            start
        }
    }

    pub fn send_dig(&mut self, x: i32, y: i32, z: i32, face: u8) -> i32 {
        let start_seq = self.alloc_seq(2);
        let _ = self.tx.send(NetCmd::Dig {
            x,
            y,
            z,
            face,
            seq: start_seq,
        });
        start_seq.wrapping_add(1)
    }

    pub fn send_dig_action(&mut self, status: i32, x: i32, y: i32, z: i32, face: u8) -> i32 {
        let seq = self.alloc_seq(1);
        let _ = self.tx.send(NetCmd::DigAction {
            status,
            x,
            y,
            z,
            face,
            seq,
        });
        seq
    }

    pub fn send_release_use_item(&self) {
        let _ = self.tx.send(NetCmd::ReleaseUseItem);
    }

    pub fn send_place(&mut self, x: i32, y: i32, z: i32, face: i32) -> i32 {
        let seq = self.alloc_seq(1);
        let _ = self.tx.send(NetCmd::Place {
            x,
            y,
            z,
            face,
            seq,
        });
        seq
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

    pub fn send_client_information(&self, settings: rc_proto::ClientInfoSettings) {
        let _ = self.tx.send(NetCmd::ClientInformation(settings));
    }

    pub fn send_container_click(
        &self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
    ) {
        let _ = self.tx.send(NetCmd::ContainerClick {
            window_id,
            state_id,
            slot,
            button,
            mode,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_container_click_ex(
        &self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
        changed_slots: Vec<(i16, Option<rc_proto::play_send::HashedStack>)>,
        carried: Option<rc_proto::play_send::HashedStack>,
    ) {
        let _ = self.tx.send(NetCmd::ContainerClickEx {
            window_id,
            state_id,
            slot,
            button,
            mode,
            changed_slots,
            carried,
        });
    }

    pub fn send_recipe_book_change_settings(&self, book_id: i32, open: bool, filtered: bool) {
        let _ = self.tx.send(NetCmd::RecipeBookChangeSettings {
            book_id,
            open,
            filtered,
        });
    }

    pub fn send_container_slot_state_changed(&self, slot_id: i32, window_id: i32, enabled: bool) {
        let _ = self.tx.send(NetCmd::ContainerSlotStateChanged {
            slot_id,
            window_id,
            enabled,
        });
    }

    pub fn send_select_bundle_item(&self, slot_id: i32, selected_item_index: i32) {
        let _ = self.tx.send(NetCmd::SelectBundleItem {
            slot_id,
            selected_item_index,
        });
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

    pub fn send_use_item(&self, hand: i32, yaw: f32, pitch: f32) -> i32 {
        let seq = self.alloc_seq(1);
        let _ = self.tx.send(NetCmd::UseItem {
            hand,
            yaw,
            pitch,
            seq,
        });
        seq
    }

    pub fn send_drop_item(&self, entire_stack: bool) {
        let _ = self.tx.send(NetCmd::DropItem { entire_stack });
    }

    pub fn send_sign_update(&self, x: i32, y: i32, z: i32, is_front: bool, lines: [String; 4]) {
        let _ = self.tx.send(NetCmd::SignUpdate {
            x,
            y,
            z,
            is_front,
            lines,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_set_command_block(
        &self,
        x: i32,
        y: i32,
        z: i32,
        command: String,
        mode: i32,
        track_output: bool,
        conditional: bool,
        always_active: bool,
    ) {
        let _ = self.tx.send(NetCmd::SetCommandBlock {
            x,
            y,
            z,
            command,
            mode,
            track_output,
            conditional,
            always_active,
        });
    }

    pub fn send_set_structure_block(&self, update: rc_proto::play_send::StructureBlockUpdate) {
        let _ = self.tx.send(NetCmd::SetStructureBlock(update));
    }

    pub fn send_edit_book(&self, slot: i32, pages: Vec<String>, title: Option<String>) {
        let _ = self.tx.send(NetCmd::EditBook { slot, pages, title });
    }

    pub fn send_rename_item(&self, name: String) {
        let _ = self.tx.send(NetCmd::RenameItem(name));
    }

    pub fn send_move_vehicle(&self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) {
        let _ = self.tx.send(NetCmd::MoveVehicle {
            x,
            y,
            z,
            yaw,
            pitch,
        });
    }

    pub fn send_paddle_boat(&self, left: bool, right: bool) {
        let _ = self.tx.send(NetCmd::PaddleBoat { left, right });
    }

    pub fn send_player_input(&self, flags: u8) {
        let _ = self.tx.send(NetCmd::PlayerInput(flags));
    }

    pub fn send_player_command_jump(&self, entity_id: i32, action_id: i32, jump_boost: i32) {
        let _ = self.tx.send(NetCmd::PlayerCommandJump {
            entity_id,
            action_id,
            jump_boost: jump_boost.clamp(0, 100),
        });
    }

    pub fn send_pick_item_from_block(&self, x: i32, y: i32, z: i32, include_data: bool) {
        let _ = self.tx.send(NetCmd::PickItemFromBlock {
            x,
            y,
            z,
            include_data,
        });
    }

    pub fn send_place_recipe(&self, window_id: i32, recipe_id: i32, make_all: bool) {
        let _ = self.tx.send(NetCmd::PlaceRecipe {
            window_id,
            recipe_id,
            make_all,
        });
    }

    pub fn send_enchant_item(&self, window_id: i32, button_id: u8) {
        let _ = self.tx.send(NetCmd::EnchantItem {
            window_id,
            button_id,
        });
    }

    pub fn send_container_button_click(&self, window_id: i32, button_id: u8) {
        let _ = self.tx.send(NetCmd::ContainerButtonClick {
            window_id,
            button_id,
        });
    }

    pub fn send_select_trade(&self, slot: i32) {
        let _ = self.tx.send(NetCmd::SelectTrade { slot });
    }

    pub fn send_set_beacon(&self, primary_effect: Option<i32>, secondary_effect: Option<i32>) {
        let _ = self.tx.send(NetCmd::SetBeacon {
            primary_effect,
            secondary_effect,
        });
    }

    #[cfg(feature = "bedrock-experimental")]
    pub fn send_bedrock_form_response(&self, form_id: u32, json_data: String) {
        let _ = self
            .tx
            .send(NetCmd::BedrockFormResponse { form_id, json_data });
    }

    #[cfg(feature = "bedrock-experimental")]
    pub fn send_bedrock_item_stack_request(
        &self,
        req_id: i32,
        src_slot: u8,
        dst_slot: u8,
        count: u8,
    ) {
        let _ = self.tx.send(NetCmd::BedrockItemStackRequest {
            req_id,
            src_slot,
            dst_slot,
            count,
        });
    }

    #[cfg(feature = "bedrock-experimental")]
    pub fn send_bedrock_emote(&self, emote_id: String) {
        let _ = self.tx.send(NetCmd::BedrockEmote(emote_id));
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_session(
    host: String,
    explicit_port: Option<u16>,
    username: String,
    protocol_version: Option<i32>,
    initial_cookies: HashMap<String, Vec<u8>>,
    mojang_session: Option<rc_proto::mojang_auth::MojangSessionConfig>,
    intent: rc_proto::HandshakeIntent,
    ev_tx: NetEventSender,
    cmd_rx: Receiver<NetCmd>,
) -> Result<(), ProtoError> {
    // N29 (v198): Auto-query `_minecraft._tcp.<host>` SRV when no explicit port was given.
    let (host, port) =
        rc_proto::srv_dns::resolve_java_endpoint(&host, explicit_port, Duration::from_millis(1500))
            .await;
    let negotiated_proto = match protocol_version {
        Some(v) => v,
        None => {
            detect_server_protocol(&host, port, JAVA_LATEST_PROTOCOL, Duration::from_secs(3)).await
        }
    };

    let mut conn = VanillaClientConn::connect_with_session_and_intent(
        &host,
        port,
        negotiated_proto,
        &username,
        mojang_session,
        intent,
        Duration::from_secs(5),
    )
    .await?;
    if !initial_cookies.is_empty() {
        conn.set_initial_cookies(initial_cookies);
    }
    conn.complete_login_to_play(Duration::from_secs(10)).await?;
    if let Err(e) = conn
        .send_client_brand(rc_proto::play_send::CLIENT_BRAND)
        .await
    {
        log::error!(
            "[rc-net] failed to report minecraft:brand ({}): {e}",
            rc_proto::play_send::CLIENT_BRAND
        );
        return Err(e);
    }
    if conn.has_signed_chat_session() {
        conn.send_chat_session_update().await?;
    }
    let chunk_pid = if conn.protocol_version() >= 779 {
        0x2F
    } else {
        0x28
    };
    let _ = ev_tx.send(NetEvent::Connected {
        protocol_version: conn.protocol_version(),
    });
    let _ = ev_tx.send(NetEvent::RegistrySynced(conn.registry().clone()));
    for pack_ev in conn.take_config_resource_packs() {
        let _ = ev_tx.send(NetEvent::World(pack_ev));
    }

    let mut section_count = 24usize;
    let mut last_client_pos: (f64, f64, f64, f32, f32) = (0.0, 64.0, 0.0, 0.0, 0.0);
    let mut chunk_batch_start: Option<std::time::Instant> = None;
    let mut spawn_teleported = false;
    let mut player_loaded_sent = false;
    let mut consecutive_decode_errors = 0u32;
    let mut last_server_teleport: Option<(f64, f64, f64, std::time::Instant)> = None;
    loop {
        // N29 (v198): Cap per-iteration outgoing drain so independent tokio KeepAlive echo
        // is never starved even if the main thread stalls and bursts queued commands.
        for _ in 0..32 {
            match cmd_rx.try_recv() {
                Ok(cmd) => match cmd {
                    NetCmd::MoveLook {
                        x,
                        y,
                        z,
                        yaw,
                        pitch,
                        on_ground,
                        horizontal_collision,
                    } => {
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
                            last_client_pos = (x, y, z, yaw, pitch);
                            conn.send_player_move_look_flags(
                                x,
                                y,
                                z,
                                yaw,
                                pitch,
                                on_ground,
                                horizontal_collision,
                            )
                            .await?;
                            conn.send_client_tick_end().await?;
                        }
                    }
                    NetCmd::Dig {
                        x,
                        y,
                        z,
                        face,
                        seq,
                    } => {
                        conn.send_player_dig(0, x, y, z, face, seq).await?;
                        conn.send_player_dig(2, x, y, z, face, seq.wrapping_add(1))
                            .await?;
                    }
                    NetCmd::DigAction {
                        status,
                        x,
                        y,
                        z,
                        face,
                        seq,
                    } => {
                        conn.send_player_dig(status, x, y, z, face, seq).await?;
                    }
                    NetCmd::ReleaseUseItem => {
                        conn.send_release_use_item().await?;
                    }
                    NetCmd::Place {
                        x,
                        y,
                        z,
                        face,
                        seq,
                    } => {
                        conn.send_use_item_on(x, y, z, face, seq).await?;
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
                    NetCmd::InteractEntity {
                        entity_id,
                        attack,
                        sneaking,
                    } => {
                        conn.send_interact_entity(entity_id, attack, sneaking)
                            .await?;
                    }
                    NetCmd::PlayerCommand {
                        entity_id,
                        action_id,
                    } => {
                        conn.send_player_command(entity_id, action_id).await?;
                    }
                    NetCmd::Respawn => {
                        conn.send_client_command(0).await?;
                    }
                    NetCmd::SwapOffhand => {
                        conn.send_swap_offhand().await?;
                    }
                    NetCmd::ClientInformation(info) => {
                        conn.send_client_information(&info).await?;
                    }
                    NetCmd::ContainerClick {
                        window_id,
                        state_id,
                        slot,
                        button,
                        mode,
                    } => {
                        conn.send_container_click(window_id, state_id, slot, button, mode)
                            .await?;
                    }
                    NetCmd::ContainerClickEx {
                        window_id,
                        state_id,
                        slot,
                        button,
                        mode,
                        changed_slots,
                        carried,
                    } => {
                        conn.send_container_click_ex(
                            window_id,
                            state_id,
                            slot,
                            button,
                            mode,
                            &changed_slots,
                            carried.as_ref(),
                        )
                        .await?;
                    }
                    NetCmd::RecipeBookChangeSettings {
                        book_id,
                        open,
                        filtered,
                    } => {
                        conn.send_recipe_book_change_settings(book_id, open, filtered)
                            .await?;
                    }
                    NetCmd::ContainerSlotStateChanged {
                        slot_id,
                        window_id,
                        enabled,
                    } => {
                        conn.send_container_slot_state_changed(slot_id, window_id, enabled)
                            .await?;
                    }
                    NetCmd::SelectBundleItem {
                        slot_id,
                        selected_item_index,
                    } => {
                        conn.send_select_bundle_item(slot_id, selected_item_index)
                            .await?;
                    }
                    NetCmd::ContainerClose { window_id } => {
                        conn.send_container_close(window_id).await?;
                    }
                    NetCmd::CommandSuggest { id, text } => {
                        conn.send_command_suggestion_request(id, &text).await?;
                    }
                    NetCmd::ResourcePackResponse { uuid, result } => {
                        conn.send_resource_pack_response(uuid, result).await?;
                    }
                    NetCmd::CustomPayload { channel, data } => {
                        conn.send_custom_payload(&channel, &data).await?;
                    }
                    NetCmd::CookieResponse { key, payload } => {
                        conn.send_cookie_response(&key, payload.as_deref()).await?;
                    }
                    NetCmd::PlayerAbilities { flying } => {
                        conn.send_player_abilities(flying).await?;
                    }
                    NetCmd::UseItem {
                        hand,
                        yaw,
                        pitch,
                        seq,
                    } => {
                        conn.send_use_item(hand, seq, yaw, pitch).await?;
                    }
                    NetCmd::DropItem { entire_stack } => {
                        conn.send_drop_item(entire_stack).await?;
                    }
                    NetCmd::SignUpdate {
                        x,
                        y,
                        z,
                        is_front,
                        lines,
                    } => {
                        conn.send_sign_update(
                            x,
                            y,
                            z,
                            is_front,
                            [&lines[0], &lines[1], &lines[2], &lines[3]],
                        )
                        .await?;
                    }
                    NetCmd::SetCommandBlock {
                        x,
                        y,
                        z,
                        command,
                        mode,
                        track_output,
                        conditional,
                        always_active,
                    } => {
                        conn.send_set_command_block(
                            x,
                            y,
                            z,
                            &command,
                            mode,
                            track_output,
                            conditional,
                            always_active,
                        )
                        .await?;
                    }
                    NetCmd::SetStructureBlock(update) => {
                        conn.send_set_structure_block(&update).await?;
                    }
                    NetCmd::EditBook { slot, pages, title } => {
                        conn.send_edit_book(slot, &pages, title.as_deref()).await?;
                    }
                    NetCmd::RenameItem(name) => {
                        conn.send_rename_item(&name).await?;
                    }
                    NetCmd::MoveVehicle {
                        x,
                        y,
                        z,
                        yaw,
                        pitch,
                    } => {
                        conn.send_move_vehicle(x, y, z, yaw, pitch).await?;
                    }
                    NetCmd::PaddleBoat { left, right } => {
                        conn.send_paddle_boat(left, right).await?;
                    }
                    NetCmd::PlayerInput(flags) => {
                        conn.send_player_input(flags).await?;
                    }
                    NetCmd::PlayerCommandJump {
                        entity_id,
                        action_id,
                        jump_boost,
                    } => {
                        conn.send_player_command_with_jump(entity_id, action_id, jump_boost)
                            .await?;
                    }
                    NetCmd::PickItemFromBlock {
                        x,
                        y,
                        z,
                        include_data,
                    } => {
                        conn.send_pick_item_from_block(x, y, z, include_data)
                            .await?;
                    }
                    NetCmd::PlaceRecipe {
                        window_id,
                        recipe_id,
                        make_all,
                    } => {
                        conn.send_place_recipe(window_id, recipe_id, make_all)
                            .await?;
                    }
                    NetCmd::EnchantItem {
                        window_id,
                        button_id,
                    } => {
                        conn.send_enchant_item(window_id, button_id).await?;
                    }
                    NetCmd::ContainerButtonClick {
                        window_id,
                        button_id,
                    } => {
                        conn.send_container_button_click(window_id, button_id)
                            .await?;
                    }
                    NetCmd::SelectTrade { slot } => {
                        conn.send_select_trade(slot).await?;
                    }
                    NetCmd::SetBeacon {
                        primary_effect,
                        secondary_effect,
                    } => {
                        conn.send_set_beacon(primary_effect, secondary_effect)
                            .await?;
                    }
                    #[cfg(feature = "bedrock-experimental")]
                    NetCmd::BedrockFormResponse { .. }
                    | NetCmd::BedrockItemStackRequest { .. }
                    | NetCmd::BedrockEmote(_) => {}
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
                    const MAX_CONSECUTIVE_DECODE_ERRORS: u32 = 16;
                    let parsed_ev = match conn.parse_play_packet(other, &body) {
                        Ok(ev) => {
                            consecutive_decode_errors = 0;
                            ev
                        }
                        Err(e) => {
                            consecutive_decode_errors = consecutive_decode_errors.saturating_add(1);
                            log::warn!(
                                "[rc-net] skipping malformed/unknown Play packet 0x{other:02X} (len={}, streak={consecutive_decode_errors}/{MAX_CONSECUTIVE_DECODE_ERRORS}): {e}",
                                body.len()
                            );
                            if consecutive_decode_errors >= MAX_CONSECUTIVE_DECODE_ERRORS {
                                return Err(e);
                            }
                            continue;
                        }
                    };
                    if let Some(ev) = parsed_ev {
                        match &ev {
                            WorldEvent::KeepAlive { id } => {
                                conn.send_keep_alive(*id).await?;
                            }
                            WorldEvent::Ping { id } => {
                                conn.send_play_pong(*id).await?;
                            }
                            WorldEvent::Chat {
                                signature: Some(sig),
                                ..
                            } => {
                                conn.record_incoming_chat_signature(*sig);
                                conn.send_chat_ack(1).await?;
                            }
                            WorldEvent::ChunkBatchFinished { batch_size } => {
                                let desired_cpt = if let Some(started) = chunk_batch_start.take() {
                                    let elapsed_ticks =
                                        (started.elapsed().as_secs_f32() * 20.0).max(0.25);
                                    let measured = ((*batch_size).max(1) as f32) / elapsed_ticks;
                                    measured.clamp(4.0, 64.0)
                                } else {
                                    20.0
                                };
                                conn.send_chunk_batch_received(desired_cpt).await?;
                            }
                            WorldEvent::Teleport {
                                x,
                                y,
                                z,
                                yaw,
                                pitch,
                                relatives,
                                teleport_id,
                                ..
                            } => {
                                let (cx, cy, cz, cyaw, cpitch) = last_client_pos;
                                let abs_x = if (*relatives & 0x01) != 0 { cx + *x } else { *x };
                                let abs_y = if (*relatives & 0x02) != 0 { cy + *y } else { *y };
                                let abs_z = if (*relatives & 0x04) != 0 { cz + *z } else { *z };
                                let abs_yaw = if (*relatives & 0x08) != 0 { cyaw + *yaw } else { *yaw };
                                let abs_pitch = if (*relatives & 0x10) != 0 { cpitch + *pitch } else { *pitch };
                                last_client_pos = (abs_x, abs_y, abs_z, abs_yaw, abs_pitch);
                                conn.send_confirm_teleport_pos(
                                    *teleport_id,
                                    abs_x,
                                    abs_y,
                                    abs_z,
                                    abs_yaw,
                                    abs_pitch,
                                )
                                .await?;
                                last_server_teleport =
                                    Some((abs_x, abs_y, abs_z, std::time::Instant::now()));
                                spawn_teleported = true;
                                if !player_loaded_sent {
                                    conn.send_player_loaded().await?;
                                    player_loaded_sent = true;
                                }
                            }
                            WorldEvent::ResourcePackPush { .. } => {
                                // N28 (v197): Defer Accepted(3)/Declined(1) to net_dispatch & user confirmation modal.
                            }
                            WorldEvent::StoreCookie { key, payload } => {
                                log::info!("[rc-net] StoreCookie '{}' ({}B)", key, payload.len());
                                conn.store_cookie(key.clone(), payload.clone());
                            }
                            WorldEvent::CookieRequest { key } => {
                                let stored = conn.registry().get_cookie(key).map(|v| v.to_vec());
                                log::info!(
                                    "[rc-net] CookieRequest '{}' -> CookieResponse (present={})",
                                    key,
                                    stored.is_some()
                                );
                                conn.send_cookie_response(key, stored.as_deref()).await?;
                                continue;
                            }
                            WorldEvent::TransferServer { host, port } => {
                                log::info!(
                                    "[rc-net] Transfer requested -> {}:{} (closing source session cleanly)",
                                    host,
                                    port
                                );
                                let _ = ev_tx.send(NetEvent::World(ev));
                                return Ok(());
                            }
                            WorldEvent::StartConfiguration => {
                                let _ = ev_tx.send(NetEvent::World(WorldEvent::StartConfiguration));
                                conn.reenter_configuration(Duration::from_secs(10)).await?;
                                if let Err(e) = conn
                                    .send_client_brand(rc_proto::play_send::CLIENT_BRAND)
                                    .await
                                {
                                    log::error!(
                                        "[rc-net] failed to report minecraft:brand ({}) after StartConfiguration: {e}",
                                        rc_proto::play_send::CLIENT_BRAND
                                    );
                                    return Err(e);
                                }
                                if conn.has_signed_chat_session() {
                                    conn.send_chat_session_update().await?;
                                }
                                let _ =
                                    ev_tx.send(NetEvent::RegistrySynced(conn.registry().clone()));
                                for pack_ev in conn.take_config_resource_packs() {
                                    let _ = ev_tx.send(NetEvent::World(pack_ev));
                                }
                                spawn_teleported = false;
                                player_loaded_sent = false;
                                last_server_teleport = None;
                                continue;
                            }
                            WorldEvent::DimensionRespawn {
                                dimension_type_id,
                                dimension_name,
                            } => {
                                if let Some(entry) = dimension_type_id
                                    .and_then(|id| conn.registry().dimension_type_by_network_id(id))
                                    .or_else(|| conn.registry().dimension_type_by_name(dimension_name))
                                {
                                    section_count = (entry.height / 16).clamp(1, 128) as usize;
                                } else {
                                    let low = dimension_name.to_ascii_lowercase();
                                    section_count = if low.contains("nether") || low.contains("end") {
                                        16
                                    } else {
                                        24
                                    };
                                }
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

#[cfg(feature = "bedrock-experimental")]
async fn run_bedrock_session(
    host: String,
    port: u16,
    username: String,
    protocol_version: Option<i32>,
    ev_tx: NetEventSender,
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
                    NetCmd::MoveLook {
                        x,
                        y,
                        z,
                        yaw,
                        pitch,
                        on_ground,
                        ..
                    } => {
                        conn.send_player_auth_input(x, y, z, yaw, pitch, 0).await?;
                        let _ = conn.send_move_player(x, y, z, yaw, pitch, on_ground).await;
                    }
                    NetCmd::BedrockFormResponse { form_id, json_data } => {
                        conn.send_modal_form_response(form_id, &json_data).await?;
                    }
                    NetCmd::BedrockItemStackRequest {
                        req_id,
                        src_slot,
                        dst_slot,
                        count,
                    } => {
                        conn.send_item_stack_request(req_id, src_slot, dst_slot, count)
                            .await?;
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
                    NetCmd::Dig {
                        x, y, z, face, ..
                    } => {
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
                        if let Ok(chunk) =
                            rc_proto::bedrock_chunk::decode_bedrock_level_chunk(&body)
                        {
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

#[cfg(feature = "bedrock-experimental")]
async fn run_nethernet_session(
    host: String,
    port: u16,
    username: String,
    protocol_version: i32,
    ev_tx: NetEventSender,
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
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw: join.yaw,
        pitch: join.pitch,
        teleport_id: 0,
        relatives: 0,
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
                NetCmd::MoveLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    ..
                } => {
                    let next = [x as f32, y as f32, z as f32];
                    let delta = [
                        next[0] - cur_pos[0],
                        next[1] - cur_pos[1],
                        next[2] - cur_pos[2],
                    ];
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
                NetCmd::Place {
                    x, y, z, face, ..
                } => {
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
                    3 => cur_input_flags |= 1u64 << 26,                  // StartSprint
                    4 => cur_input_flags &= !(1u64 << 26),               // StopSprint
                    8 => cur_input_flags |= 1u64 << 31,                  // StartGlide (Elytra)
                    _ => {}
                },
                NetCmd::Dig { x, y, z, face, .. } => {
                    let actions = [
                        (0, [x, y, z], face as i32),  // StartBreak
                        (26, [x, y, z], face as i32), // PredictDestroyBlock
                        (2, [x, y, z], face as i32),  // StopBreak
                    ];
                    conn.send_player_auth_input_block_actions(
                        cur_pos, cur_yaw, cur_pitch, &actions,
                    )
                    .await?;
                }
                NetCmd::DigAction {
                    status,
                    x,
                    y,
                    z,
                    face,
                    ..
                } => {
                    let be_act = match status {
                        0 => 0,  // StartBreak
                        1 => 1,  // AbortBreak
                        2 => 26, // PredictDestroyBlock
                        _ => 2,  // StopBreak
                    };
                    conn.send_player_auth_input_block_actions(
                        cur_pos,
                        cur_yaw,
                        cur_pitch,
                        &[(be_act, [x, y, z], face as i32)],
                    )
                    .await?;
                }
                NetCmd::InteractEntity {
                    entity_id, attack, ..
                } => {
                    let rid = entity_id.max(0) as u64;
                    let _ = conn.send_interact_mouse_over(rid, [0.0, 1.0, 0.0]).await;
                    if attack {
                        conn.send_attack_entity(rid, cur_slot, cur_pos, [0.0, 1.0, 0.0])
                            .await?;
                        let _ = conn.send_animate_swing().await;
                    } else {
                        let held_raw = inv_cache
                            .get(&(cur_slot as u8))
                            .map(encode_item_instance)
                            .unwrap_or_else(|| vec![0u8; 8]);
                        conn.send_interact_entity_with_item(
                            rid,
                            cur_slot,
                            &held_raw,
                            cur_pos,
                            [0.0, 1.0, 0.0],
                        )
                        .await?;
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
                    if let Ok(mut chunk) =
                        rc_proto::bedrock_chunk::decode_bedrock_level_chunk(&body)
                    {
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
                            column_sections
                                .insert((chunk.chunk_x, chunk.chunk_z), chunk.sections.clone());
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
                                    let col =
                                        column_sections.entry((cx, cz)).or_insert_with(|| {
                                            (0..24)
                                                .map(|_| DecodedSection {
                                                    block_count: 0,
                                                    states: Vec::new(),
                                                    primary_biome: None,
                                                    biomes_4x4x4: None,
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
                                    block_entities: Vec::new(),
                                    light: None,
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
                                    components: None,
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
                                components: None,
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
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::Chat {
                            message,
                            component: None,
                            trust: rc_proto::ChatTrustKind::System,
                            sender_uuid: None,
                            signature: None,
                        }));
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
                    if let Some((dim, dpos, _respawn, loading_id)) =
                        parse_change_dimension_full(&body)
                    {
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
                            dimension_type_id: None,
                            dimension_name: dim_name.to_owned(),
                        }));
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::Teleport {
                            x: dpos[0] as f64,
                            y: dpos[1] as f64,
                            z: dpos[2] as f64,
                            vx: 0.0,
                            vy: 0.0,
                            vz: 0.0,
                            yaw: cur_yaw,
                            pitch: cur_pitch,
                            teleport_id: 0,
                            relatives: 0,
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
                                vx: 0.0,
                                vy: 0.0,
                                vz: 0.0,
                                yaw: cur_yaw,
                                pitch: cur_pitch,
                                teleport_id: 0,
                                relatives: 0,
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
                                title_component: None,
                                health: be.health_pct.clamp(0.0, 1.0),
                                color: 0,
                                division: 0,
                            },
                            2 => BossBarAction::Remove,
                            4 => BossBarAction::UpdateHealth {
                                health: be.health_pct.clamp(0.0, 1.0),
                            },
                            5 => BossBarAction::UpdateTitle {
                                title: be.title,
                                title_component: None,
                            },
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
                        if unique_to_runtime.len() >= 8192 {
                            unique_to_runtime.clear();
                            entity_positions.clear();
                        }
                        unique_to_runtime.insert(a.unique_id, a.runtime_id);
                        entity_positions.insert(a.runtime_id, a.pos);
                        let _ = ev_tx.send(NetEvent::World(WorldEvent::EntitySpawn {
                            id: a.runtime_id as i32,
                            uuid: [0u8; 16],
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
                    let _ = ev_tx.send(NetEvent::World(WorldEvent::Disconnect {
                        reason,
                        component: None,
                    }));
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
        let mut out = ChunkSection::empty();
        if let Some(grid) = sec.biomes_4x4x4 {
            out.set_biomes_4x4x4(grid);
        } else if let Some(bid) = sec.primary_biome {
            out.set_uniform_biome(bid.min(u16::MAX as u32) as u16);
        }
        if sec.block_count <= 0 {
            world.insert_section(sp, out);
            touched.push(sp);
            continue;
        }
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
        out.try_compact();
        world.insert_section(sp, out);
        touched.push(sp);
    }
    touched
}
