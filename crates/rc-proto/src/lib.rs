//! Minecraft Java Edition protocol boundary & version-agnostic internal IR.
//!
//! All wire-format quirks (VarInt, packet IDs, compression, encryption) stay
//! isolated here so Mojang updates never leak into `rc-world`, `rc-mesh`, or `rc-sim`.

pub mod chunk;
pub use chunk::{
    BannerPatternLayer, CommandBlockNbtData, DecodedBlockEntity, SignNbtData, SignTextFace,
    StructureBlockNbtData,
};
pub mod conn;
mod nbt;
mod play_decode;
pub mod play_send;
pub use play_decode::{
    EntityAttributeEntry, EntityAttributeModifier, EntityAttributesPacket, EntityDataPacket,
    EntityMetadataEntry, EntityMetadataValue, EntitySlotData, FireworkExplosion, FireworkShape,
    PlayerPositionSync,
};
pub use play_send::{
    ClientInfoSettings, MoveFlags, PlayerCommandAction, SequenceCounter, SlotItem,
    encode_client_information, encode_confirm_teleport,
    encode_container_button_click, encode_container_click, encode_move_player_pos,
    encode_move_player_pos_rot, encode_move_player_rot, encode_move_player_status_only,
    encode_player_command, encode_rename_item, encode_select_trade, encode_set_beacon,
    encode_use_item, encode_use_item_on,
};
#[cfg(feature = "bedrock-experimental")]
pub mod bedrock;
#[cfg(feature = "bedrock-experimental")]
pub mod bedrock_chunk;
pub mod crypto;
pub mod item_components;
pub mod java_registry;
pub mod lan_discovery;
pub mod light_packet;
pub mod mojang_auth;
#[cfg(feature = "bedrock-experimental")]
pub mod nethernet;
#[cfg(feature = "bedrock-experimental")]
pub mod raknet_split;
pub mod srv_dns;
pub mod text_component;

/// Latest Minecraft: Java Edition release & protocol (Deep Freeze, Dec 2026).
pub const JAVA_LATEST_VERSION: &str = "26.4.1";
pub const JAVA_LATEST_PROTOCOL: i32 = 779;

/// Latest Minecraft: Bedrock Edition release & protocol (Deep Freeze, Dec 2026).
pub const BEDROCK_LATEST_VERSION: &str = "26.71";
pub const BEDROCK_LATEST_PROTOCOL: i32 = 2259;

/// Target server edition for unified dual-edition connections.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ServerEdition {
    Java,
    Bedrock,
}

impl ServerEdition {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Java => 25565,
            Self::Bedrock => 19132,
        }
    }

    pub fn from_port(port: u16) -> Self {
        if port == 19132 || port == 19133 {
            Self::Bedrock
        } else {
            Self::Java
        }
    }

    pub fn parse(s: &str, port: u16) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bedrock" | "mcbe" | "be" | "pe" => Self::Bedrock,
            "java" | "mcje" | "je" => Self::Java,
            _ => Self::from_port(port),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Bedrock => "bedrock",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Java => "JAVA",
            Self::Bedrock => "BEDROCK",
        }
    }
}

use std::fmt;
use std::io::{Read, Write};
use std::time::Duration;

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoError {
    UnexpectedEof,
    VarIntTooLong,
    InvalidUtf8,
    StringTooLong { len: usize, max: usize },
    Compression(String),
    Io(String),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of packet buffer"),
            Self::VarIntTooLong => write!(f, "VarInt exceeded 5 bytes"),
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 string in packet"),
            Self::StringTooLong { len, max } => write!(f, "string length {len} exceeds max {max}"),
            Self::Compression(msg) => write!(f, "compression error: {msg}"),
            Self::Io(msg) => write!(f, "network I/O error: {msg}"),
        }
    }
}

impl std::error::Error for ProtoError {}

/// Write a Minecraft VarInt into `out`.
pub fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut u = value as u32;
    loop {
        if (u & !0x7F) == 0 {
            out.push(u as u8);
            break;
        }
        out.push(((u & 0x7F) | 0x80) as u8);
        u >>= 7;
    }
}

/// Read a Minecraft VarInt from `buf`, advancing `cursor`.
pub fn read_varint(buf: &[u8], cursor: &mut usize) -> Result<i32, ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0u32;
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let byte = buf[*cursor];
        *cursor += 1;
        result |= ((byte & 0x7F) as u32).wrapping_shl(7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err(ProtoError::VarIntTooLong);
        }
        if (byte & 0x80) == 0 {
            break;
        }
    }
    Ok(result as i32)
}

/// Read a Minecraft VarLong from `buf`, advancing `cursor`.
pub fn read_varlong(buf: &[u8], cursor: &mut usize) -> Result<i64, ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0u64;
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let byte = buf[*cursor];
        *cursor += 1;
        if num_read >= 10 {
            return Err(ProtoError::VarIntTooLong);
        }
        result |= ((byte & 0x7F) as u64) << (7 * num_read);
        num_read += 1;
        if (byte & 0x80) == 0 {
            break;
        }
    }
    Ok(result as i64)
}

/// Read a VarInt asynchronously from a `tokio` reader.
pub async fn read_varint_async<R: AsyncReadExt + Unpin>(reader: &mut R) -> Result<i32, ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0u32;
    loop {
        let byte = reader
            .read_u8()
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if num_read >= 5 {
            return Err(ProtoError::VarIntTooLong);
        }
        result |= ((byte & 0x7F) as u32) << (7 * num_read);
        num_read += 1;
        if (byte & 0x80) == 0 {
            break;
        }
    }
    Ok(result as i32)
}

/// Write a length-prefixed UTF-8 string into `out`.
pub fn write_string(out: &mut Vec<u8>, s: &str) {
    write_varint(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}

/// Read a length-prefixed UTF-8 string from `buf`.
pub fn read_string(buf: &[u8], cursor: &mut usize, max_len: usize) -> Result<String, ProtoError> {
    let len = read_varint(buf, cursor)?;
    if len < 0 || (len as usize) > max_len {
        return Err(ProtoError::StringTooLong {
            len: len.max(0) as usize,
            max: max_len,
        });
    }
    let len = len as usize;
    let end = (*cursor)
        .checked_add(len)
        .ok_or(ProtoError::UnexpectedEof)?;
    if end > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let slice = &buf[*cursor..end];
    *cursor = end;
    std::str::from_utf8(slice)
        .map(str::to_owned)
        .map_err(|_| ProtoError::InvalidUtf8)
}

/// Frame an uncompressed packet payload (`[length VarInt][payload]`).
pub fn frame_uncompressed(payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 5);
    write_varint(&mut frame, payload.len() as i32);
    frame.extend_from_slice(payload);
    frame
}

/// Frame a compressed packet (`[packet_len][data_len][payload or zlib(payload)]`).
pub fn frame_compressed(payload: &[u8], threshold: usize) -> Result<Vec<u8>, ProtoError> {
    let mut inner = Vec::with_capacity(payload.len() + 5);
    if payload.len() >= threshold {
        write_varint(&mut inner, payload.len() as i32);
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder
            .write_all(payload)
            .map_err(|e| ProtoError::Compression(e.to_string()))?;
        let compressed = encoder
            .finish()
            .map_err(|e| ProtoError::Compression(e.to_string()))?;
        inner.extend_from_slice(&compressed);
    } else {
        write_varint(&mut inner, 0);
        inner.extend_from_slice(payload);
    }
    Ok(frame_uncompressed(&inner))
}

/// Decode a compressed packet body (after outer `packet_len` frame has been stripped).
pub fn decode_compressed(body: &[u8]) -> Result<Vec<u8>, ProtoError> {
    const MAX_DECOMPRESSED_LEN: i32 = 16 * 1024 * 1024;
    let mut cursor = 0;
    let data_len = read_varint(body, &mut cursor)?;
    let rest = &body[cursor..];
    if data_len == 0 {
        return Ok(rest.to_vec());
    }
    if !(0..=MAX_DECOMPRESSED_LEN).contains(&data_len) {
        return Err(ProtoError::Compression(format!(
            "invalid decompressed data_len: {data_len}"
        )));
    }
    let expected = data_len as usize;
    let mut decoder = ZlibDecoder::new(rest);
    let mut out = Vec::with_capacity(expected.min(64 * 1024));
    Read::take(&mut decoder, (expected as u64) + 1)
        .read_to_end(&mut out)
        .map_err(|e| ProtoError::Compression(e.to_string()))?;
    if out.len() != expected {
        return Err(ProtoError::Compression(format!(
            "decompressed length mismatch: expected {expected}, got {}",
            out.len()
        )));
    }
    Ok(out)
}

/// Next protocol state requested during Handshake.
#[repr(i32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HandshakeIntent {
    Status = 1,
    Login = 2,
    Transfer = 3,
}

/// Uncompressed Handshake packet (`0x00`, Serverbound).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandshakePacket {
    pub protocol_version: i32,
    pub server_address: String,
    pub server_port: u16,
    pub intent: HandshakeIntent,
}

impl HandshakePacket {
    /// Normalize Java 26.4+ `minecraft:intention` host syntax (`<id>@<host>` -> `<host>?_id=<id>`).
    pub fn normalized_address(&self) -> String {
        if let Some((id, host)) = self.server_address.split_once('@') {
            if !id.is_empty() && !host.is_empty() {
                return format!("{host}?_id={id}");
            }
        }
        self.server_address.clone()
    }

    pub fn encode_framed(&self) -> Vec<u8> {
        let addr = self.normalized_address();
        let mut payload = Vec::with_capacity(addr.len() + 16);
        write_varint(&mut payload, 0x00);
        write_varint(&mut payload, self.protocol_version);
        write_string(&mut payload, &addr);
        payload.extend_from_slice(&self.server_port.to_be_bytes());
        write_varint(&mut payload, self.intent as i32);
        frame_uncompressed(&payload)
    }
}

/// Live Minecraft Java Edition Server List Ping (SLP) over async `tokio` TCP.
///
/// Works against any vanilla/Paper/Realms endpoint supporting the Java protocol.
pub async fn ping_server(
    host: &str,
    port: u16,
    protocol_version: i32,
    timeout: Duration,
) -> Result<String, ProtoError> {
    tokio::time::timeout(timeout, async {
        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let handshake = HandshakePacket {
            protocol_version,
            server_address: host.to_owned(),
            server_port: port,
            intent: HandshakeIntent::Status,
        };
        stream
            .write_all(&handshake.encode_framed())
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        // Status Request packet (0x00, empty payload).
        stream
            .write_all(&frame_uncompressed(&[0x00]))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let frame_len = read_varint_async(&mut stream).await?;
        if frame_len <= 0 || frame_len > 2 * 1024 * 1024 {
            return Err(ProtoError::Io(format!(
                "invalid status frame length: {frame_len}"
            )));
        }
        let mut payload = vec![0u8; frame_len as usize];
        stream
            .read_exact(&mut payload)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let mut cursor = 0;
        let packet_id = read_varint(&payload, &mut cursor)?;
        if packet_id != 0x00 {
            return Err(ProtoError::Io(format!(
                "unexpected status packet id: {packet_id}"
            )));
        }
        read_string(&payload, &mut cursor, 32767 * 4)
    })
    .await
    .map_err(|_| ProtoError::Io("server ping timed out".to_owned()))?
}

/// Extract `"protocol": <number>` from a Minecraft SLP status JSON response without external deps.
pub fn extract_protocol_from_status_json(json: &str) -> Option<i32> {
    let key = "\"protocol\"";
    let start = json.find(key)? + key.len();
    let rest = &json[start..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let mut end = 0usize;
    for (idx, b) in after.bytes().enumerate() {
        if (idx == 0 && b == b'-') || b.is_ascii_digit() {
            end = idx + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        None
    } else {
        after[..end].parse::<i32>().ok()
    }
}

/// Auto-detect a vanilla server's protocol version via SLP ping, falling back to `fallback`.
pub async fn detect_server_protocol(
    host: &str,
    port: u16,
    fallback: i32,
    timeout: Duration,
) -> i32 {
    match ping_server(host, port, fallback, timeout).await {
        Ok(json) => extract_protocol_from_status_json(&json).unwrap_or(fallback),
        Err(_) => fallback,
    }
}

/// Server-driven Boss Bar delta (`0x0A` BossEvent in 1.21.4).
/// Chat message cryptographic / origin trust category for the 1.19.1+ left-edge color bar.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum ChatTrustKind {
    #[default]
    System,
    Signed,
    Modified,
    Unsigned,
}

/// Server-driven Boss Bar delta (`0x0A` BossEvent in 1.21.4 / 26.4.1).
#[derive(Clone, Debug)]
pub enum BossBarAction {
    Add {
        title: String,
        title_component: Option<text_component::TextComponent>,
        health: f32,
        color: u8,
        division: u8,
    },
    Remove,
    UpdateHealth {
        health: f32,
    },
    UpdateTitle {
        title: String,
        title_component: Option<text_component::TextComponent>,
    },
    UpdateStyle {
        color: u8,
        division: u8,
    },
    UpdateFlags {
        flags: u8,
    },
}

/// Player list entry delta from `PlayerInfoUpdate` (`0x40`).
#[derive(Clone, Debug)]
pub struct PlayerListDelta {
    pub uuid: [u8; 16],
    pub name: Option<String>,
    pub display_name: Option<text_component::TextComponent>,
    pub gamemode: Option<i32>,
    pub ping_ms: Option<i32>,
    pub listed: Option<bool>,
    pub skin_url: Option<String>,
    pub skin_is_slim: bool,
    pub cape_url: Option<String>,
}

/// Version-agnostic internal events emitted from `rc-proto` to the engine.
/// W47: Extra protocol payload attached to parameterized `LevelParticles` packets.
#[derive(Clone, Debug, PartialEq)]
pub enum ParticleExtra {
    None,
    BlockState(i32),
    Dust { rgb: [f32; 3], scale: f32 },
    ColorRgba(u32),
    Item(i32),
}

/// N24 (v193): Synced recipe book entry from S2C `RecipeBookAdd` (`0x4C` on protocol 779).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeBookEntry {
    pub display_id: i32,
    pub category_id: i32,
    pub group_id: Option<i32>,
    pub result_item_id: Option<i32>,
    pub show_notification: bool,
    pub highlight: bool,
}

/// W54: Icon decoration marker on a Vanilla filled map (`MapItemData`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapDecoration {
    pub icon_type: i32,
    pub x: i8,
    pub z: i8,
    pub rot: u8,
}

#[derive(Clone, Debug)]
pub enum WorldEvent {
    Login {
        entity_id: i32,
    },
    KeepAlive {
        id: i64,
    },
    Ping {
        id: i32,
    },
    ChunkBatchFinished {
        batch_size: i32,
    },
    ChunkUnload {
        chunk_x: i32,
        chunk_z: i32,
    },
    BlockChanged {
        x: i32,
        y: i32,
        z: i32,
        state_id: u32,
    },
    MultiBlockChanged(Vec<(i32, i32, i32, u32)>),
    BlockDestruction {
        entity_id: i32,
        x: i32,
        y: i32,
        z: i32,
        stage: u8,
    },
    Teleport {
        x: f64,
        y: f64,
        z: f64,
        vx: f64,
        vy: f64,
        vz: f64,
        yaw: f32,
        pitch: f32,
        relatives: i32,
        teleport_id: i32,
    },
    EntitySpawn {
        id: i32,
        uuid: [u8; 16],
        entity_type: i32,
        x: f64,
        y: f64,
        z: f64,
    },
    EntityMove {
        id: i32,
        x: f64,
        y: f64,
        z: f64,
    },
    EntityMoveDelta {
        id: i32,
        dx: f64,
        dy: f64,
        dz: f64,
    },
    EntityRemove {
        ids: Vec<i32>,
    },
    EntityAnimation {
        id: i32,
        animation: u8,
    },
    EntityVelocity {
        id: i32,
        vx: f32,
        vy: f32,
        vz: f32,
    },
    EntityAttributes {
        entity_id: i32,
        entries: Vec<EntityAttributeEntry>,
    },
    Explosion {
        x: f64,
        y: f64,
        z: f64,
        knockback: Option<[f64; 3]>,
    },
    HurtAnimation {
        id: i32,
        yaw: f32,
    },
    EntityEvent {
        id: i32,
        status: u8,
    },
    LevelEvent {
        event: i32,
        x: i32,
        y: i32,
        z: i32,
        data: i32,
    },
    BlockEntityData {
        x: i32,
        y: i32,
        z: i32,
        kind: i32,
        sign_text: Option<SignNbtData>,
        banner_patterns: Vec<BannerPatternLayer>,
        campfire_items: [Option<String>; 4],
        spawner_entity: Option<String>,
        command_block: Option<CommandBlockNbtData>,
        structure_block: Option<StructureBlockNbtData>,
    },
    GameEvent {
        event: u8,
        value: f32,
    },
    TimeUpdate {
        world_age: i64,
        time_of_day: i64,
    },
    HealthUpdate {
        health: f32,
        food: i32,
        saturation: f32,
    },
    ExperienceUpdate {
        progress: f32,
        level: i32,
        total_xp: i32,
    },
    HeldSlotUpdate {
        slot: u8,
    },
    TitleText {
        text: String,
        component: Option<text_component::TextComponent>,
    },
    SubtitleText {
        text: String,
        component: Option<text_component::TextComponent>,
    },
    ActionBarText {
        text: String,
        component: Option<text_component::TextComponent>,
    },
    TitlesAnimation {
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    },
    BossBar {
        uuid: [u8; 16],
        action: BossBarAction,
    },
    PlayerInfoUpdate {
        entries: Vec<PlayerListDelta>,
    },
    PlayerInfoRemove {
        uuids: Vec<[u8; 16]>,
    },
    DimensionRespawn {
        dimension_type_id: Option<i32>,
        dimension_name: String,
    },
    ScoreboardObjective {
        name: String,
        mode: u8,
        display_name: String,
        display_component: Option<text_component::TextComponent>,
    },
    ScoreboardDisplay {
        position: i32,
        name: String,
    },
    ScoreboardScore {
        owner: String,
        objective: String,
        score: i32,
        display_name: Option<String>,
        display_component: Option<text_component::TextComponent>,
    },
    ScoreboardReset {
        owner: String,
        objective: Option<String>,
    },
    ContainerOpen {
        window_id: i32,
        window_type: i32,
        title: String,
    },
    ContainerClose {
        window_id: i32,
    },
    ContainerSetSlot {
        window_id: i32,
        state_id: i32,
        slot: i16,
        item_count: i32,
        item_id: i32,
        components: Option<item_components::ItemDisplayComponents>,
    },
    ContainerSetContent {
        window_id: i32,
        state_id: i32,
        slots: Vec<(i32, i32)>,
        slot_components: Vec<Option<item_components::ItemDisplayComponents>>,
        carried: (i32, i32),
        carried_components: Option<item_components::ItemDisplayComponents>,
    },
    SetCooldown {
        cooldown_group: String,
        ticks: i32,
    },
    BlockChangedAck {
        sequence: i32,
    },
    CommandsTree {
        root_commands: Vec<String>,
    },
    CommandSuggestions {
        id: i32,
        start: i32,
        length: i32,
        matches: Vec<String>,
    },
    ResourcePackPush {
        uuid: [u8; 16],
        url: String,
        hash: String,
        forced: bool,
        prompt: Option<String>,
    },
    ResourcePackPop {
        uuid: Option<[u8; 16]>,
    },
    PlayerAbilities {
        flags: u8,
        fly_speed: f32,
        fov_modifier: f32,
    },
    SoundEffect {
        sound_id: i32,
        sound_name: Option<String>,
        fixed_range: Option<f32>,
        category: i32,
        x: f64,
        y: f64,
        z: f64,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    SoundEntity {
        sound_id: i32,
        sound_name: Option<String>,
        fixed_range: Option<f32>,
        category: i32,
        entity_id: i32,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    StopSound {
        category: Option<i32>,
        sound_name: Option<String>,
    },
    LevelParticles {
        particle_id: i32,
        x: f64,
        y: f64,
        z: f64,
        ox: f32,
        oy: f32,
        oz: f32,
        speed: f32,
        count: i32,
        extra: ParticleExtra,
    },
    UpdateMobEffect {
        entity_id: i32,
        effect_id: i32,
        amplifier: i32,
        duration: i32,
        flags: u8,
    },
    RemoveMobEffect {
        entity_id: i32,
        effect_id: i32,
    },
    TransferServer {
        host: String,
        port: u16,
    },
    TeamUpdate {
        name: String,
        mode: u8,
        prefix: String,
        suffix: String,
        color: i32,
        entities: Vec<String>,
    },
    OpenSignEditor {
        x: i32,
        y: i32,
        z: i32,
        is_front: bool,
    },
    OpenBook {
        hand: i32,
    },
    SetPassengers {
        vehicle_id: i32,
        passenger_ids: Vec<i32>,
    },
    WorldBorderInit {
        x: f64,
        z: f64,
        old_diameter: f64,
        new_diameter: f64,
        speed_ms: i64,
        warning_blocks: i32,
    },
    WorldBorderSize {
        diameter: f64,
    },
    WorldBorderCenter {
        x: f64,
        z: f64,
    },
    WorldBorderLerpSize {
        old_diameter: f64,
        new_diameter: f64,
        speed_ms: i64,
    },
    ChunkLightUpdate {
        chunk_x: i32,
        chunk_z: i32,
        sky_mask: u64,
        block_mask: u64,
        light: Option<crate::light_packet::LightData>,
    },
    TabListHeaderFooter {
        header: String,
        footer: String,
        header_component: Option<text_component::TextComponent>,
        footer_component: Option<text_component::TextComponent>,
    },
    AdvancementUnlocked {
        id: String,
        title: String,
    },
    BlockEvent {
        x: i32,
        y: i32,
        z: i32,
        action_id: u8,
        action_param: u8,
        block_type: i32,
    },
    EntityMetadataFlags {
        entity_id: i32,
        flags: u8,
    },
    EntityItemData {
        entity_id: i32,
        item_id: i32,
        count: i32,
        enchanted: bool,
    },
    EntityFrameRotation {
        entity_id: i32,
        rotation: u8,
    },
    EntityPaintingVariant {
        entity_id: i32,
        variant_id: i32,
    },
    EntityBabyFlag {
        entity_id: i32,
        is_baby: bool,
    },
    EntityCreeperState {
        entity_id: i32,
        state: i32,
    },
    EntitySkinLayers {
        entity_id: i32,
        mask: u8,
    },
    /// Aggregated `SetEntityData` packet when 2+ tracked metadata fields arrive together
    /// (or when mob sub-state / variant / health fields arrive).
    EntityDataBatch {
        entity_id: i32,
        flags: Option<u8>,
        item_slot: Option<(i32, i32, bool)>,
        item_frame_rotation: Option<u8>,
        painting_variant: Option<i32>,
        is_baby: Option<bool>,
        creeper_state: Option<i32>,
        skin_layers_mask: Option<u8>,
        mob_data_byte: Option<u8>,
        mob_bool_flag: Option<bool>,
        variant_id: Option<i32>,
        health: Option<f32>,
    },
    EntityEquipment {
        entity_id: i32,
        slots: Vec<(u8, i32)>,
    },
    AwardStats {
        entries: Vec<(i32, i32, i32)>,
    },
    /// R58 (v58): Full `UpdateAdvancements` sync batch (reset flag, added `(id, title)`, removed IDs).
    AdvancementsSync {
        reset: bool,
        added: Vec<(String, String)>,
        removed: Vec<String>,
    },
    ContainerSetData {
        window_id: i32,
        property: i16,
        value: i16,
    },
    MapItemData {
        map_id: i32,
        scale: u8,
        locked: bool,
        decorations: Vec<MapDecoration>,
        x: u8,
        z: u8,
        w: u8,
        h: u8,
        data: Vec<u8>,
    },
    MerchantOffers {
        window_id: i32,
        offers: Vec<(i32, i32, i32, i32, i32, i32)>,
    },
    BedrockToast {
        title: String,
        content: String,
    },
    BedrockModalForm {
        form_id: u32,
        form_json: String,
    },
    BedrockInventoryContent {
        window_id: u32,
        slots: Vec<(i32, i32)>,
    },
    BedrockInventorySlot {
        window_id: u32,
        slot: u32,
        item_id: i32,
        count: i32,
    },
    BedrockEmote {
        entity_id: i32,
        emote_id: String,
    },
    ServerLinks {
        links: Vec<(String, String)>,
    },
    /// Server requests dynamic return to Configuration state without closing TCP (N27).
    StartConfiguration,
    BedrockChunkPublisher {
        x: i32,
        y: i32,
        z: i32,
        radius_blocks: u32,
    },
    CookieRequest {
        key: String,
    },
    StoreCookie {
        key: String,
        payload: Vec<u8>,
    },
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    UpdateRecipes {
        property_set_count: usize,
        stonecutter_count: usize,
    },
    RecipeBookAdd {
        entries: Vec<RecipeBookEntry>,
        replace: bool,
    },
    RecipeBookRemove {
        display_ids: Vec<i32>,
    },
    RecipeBookSettings {
        crafting_open: bool,
        crafting_filtered: bool,
        furnace_open: bool,
        furnace_filtered: bool,
        blast_furnace_open: bool,
        blast_furnace_filtered: bool,
        smoker_open: bool,
        smoker_filtered: bool,
    },
    Chat {
        message: String,
        component: Option<text_component::TextComponent>,
        trust: ChatTrustKind,
        sender_uuid: Option<[u8; 16]>,
        signature: Option<[u8; 256]>,
    },
    Disconnect {
        reason: String,
        component: Option<text_component::TextComponent>,
    },
}

/// Version-agnostic player intents sent from the engine back to `rc-proto`.
#[derive(Clone, Debug)]
pub enum ClientIntent {
    Move {
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
    },
    Look {
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    ConfirmTeleport {
        teleport_id: i32,
    },
    KeepAliveAck {
        id: i64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip_edge_cases() {
        for value in [0, 1, 127, 128, 255, 25565, 2_147_483_647, -1] {
            let mut buf = Vec::new();
            write_varint(&mut buf, value);
            let mut cursor = 0;
            let decoded = read_varint(&buf, &mut cursor).unwrap();
            assert_eq!(decoded, value);
            assert_eq!(cursor, buf.len());
        }
    }

    #[test]
    fn extract_protocol_version_from_slp_json() {
        let json = r#"{"version":{"name":"26.4","protocol":772},"players":{"max":20,"online":0}}"#;
        assert_eq!(extract_protocol_from_status_json(json), Some(772));
        assert_eq!(extract_protocol_from_status_json(r#"{"version":{}}"#), None);
    }

    #[test]
    fn handshake_packet_encodes_valid_frame() {
        let pkt = HandshakePacket {
            protocol_version: 769,
            server_address: "127.0.0.1".to_owned(),
            server_port: 25565,
            intent: HandshakeIntent::Login,
        };
        let frame = pkt.encode_framed();
        let mut cursor = 0;
        let frame_len = read_varint(&frame, &mut cursor).unwrap() as usize;
        assert_eq!(cursor + frame_len, frame.len());
        assert_eq!(read_varint(&frame, &mut cursor).unwrap(), 0x00);
        assert_eq!(read_varint(&frame, &mut cursor).unwrap(), 769);
        assert_eq!(read_string(&frame, &mut cursor, 255).unwrap(), "127.0.0.1");
    }

    #[test]
    fn compressed_packet_roundtrip_both_paths() {
        let small = b"hello-mc".to_vec();
        let framed = frame_compressed(&small, 256).unwrap();
        let mut c = 0;
        let len = read_varint(&framed, &mut c).unwrap() as usize;
        let decoded = decode_compressed(&framed[c..c + len]).unwrap();
        assert_eq!(decoded, small);

        let big = vec![b'A'; 4096];
        let framed_big = frame_compressed(&big, 256).unwrap();
        assert!(framed_big.len() < big.len());
        let mut c2 = 0;
        let len2 = read_varint(&framed_big, &mut c2).unwrap() as usize;
        let decoded_big = decode_compressed(&framed_big[c2..c2 + len2]).unwrap();
        assert_eq!(decoded_big, big);
    }

    #[tokio::test]
    async fn tcp_loopback_server_list_ping_roundtrip() {
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let expected_json = r#"{"version":{"name":"26.4","protocol":769},"players":{"max":20,"online":0},"description":{"text":"Vanilla Loopback"}}"#;

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let hs_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut hs_buf = vec![0u8; hs_len];
            sock.read_exact(&mut hs_buf).await.unwrap();
            let mut c = 0;
            assert_eq!(read_varint(&hs_buf, &mut c).unwrap(), 0x00);
            assert_eq!(read_varint(&hs_buf, &mut c).unwrap(), 769);
            let _host = read_string(&hs_buf, &mut c, 255).unwrap();
            c += 2;
            assert_eq!(
                read_varint(&hs_buf, &mut c).unwrap(),
                HandshakeIntent::Status as i32
            );

            let req_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut req_buf = vec![0u8; req_len];
            sock.read_exact(&mut req_buf).await.unwrap();
            assert_eq!(req_buf, [0x00]);

            let mut payload = Vec::new();
            write_varint(&mut payload, 0x00);
            write_string(&mut payload, expected_json);
            sock.write_all(&frame_uncompressed(&payload)).await.unwrap();
        });

        let response = ping_server("127.0.0.1", addr.port(), 769, Duration::from_secs(3))
            .await
            .expect("loopback ping should succeed");
        server.await.unwrap();
        assert_eq!(response, expected_json);
    }
}
