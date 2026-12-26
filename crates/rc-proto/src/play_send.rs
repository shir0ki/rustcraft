//! Java Edition Play-phase client-to-server (C2S) packet encoders & senders.

use crate::ProtoError;
use crate::conn::{ConnState, VanillaClientConn, pack_block_pos};
use crate::{write_string, write_varint};

/// Compact item stack representation for Java Play `ContainerClick` C2S encoding.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SlotItem {
    pub item_id: i32,
    pub count: i32,
}

/// Client settings transmitted in Java Edition `ClientInformation` (`0x00` in Configuration & Play).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientInfoSettings {
    pub locale: String,
    pub view_distance: u8,
    /// `0` = Full, `1` = Commands Only, `2` = Hidden
    pub chat_mode: u8,
    pub chat_colors: bool,
    /// 7-bit Vanilla skin customization bitmask (`0x01` Cape .. `0x40` Hat).
    pub displayed_skin_parts: u8,
    pub main_hand_left: bool,
    pub enable_text_filtering: bool,
    pub allow_server_listings: bool,
    /// `0` = All, `1` = Decreased, `2` = Minimal
    pub particle_status: u8,
}

impl Default for ClientInfoSettings {
    fn default() -> Self {
        Self {
            locale: "en_us".to_owned(),
            view_distance: 10,
            chat_mode: 0,
            chat_colors: true,
            displayed_skin_parts: 0x7F,
            main_hand_left: false,
            enable_text_filtering: false,
            allow_server_listings: true,
            particle_status: 0,
        }
    }
}

/// Encode Java 1.21.2+ / 26.4.1 (Protocol 779) `ClientInformation` (`0x00` in Configuration).
pub fn encode_client_information(settings: &ClientInfoSettings) -> Vec<u8> {
    encode_client_information_for_state(settings, true, crate::JAVA_LATEST_PROTOCOL)
}

/// Encode `ClientInformation` with state-aware packet ID:
/// - Configuration state: `0x00`
/// - Play state: `0x0E` (Protocol >= 779 / 26.4.1) or `0x0C` (1.21.4 / 769)
pub fn encode_client_information_for_state(
    settings: &ClientInfoSettings,
    in_configuration: bool,
    protocol_version: i32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(32);
    let pkt_id = if in_configuration {
        0x00
    } else if protocol_version >= 779 {
        0x0E
    } else {
        0x0C
    };
    write_varint(&mut pkt, pkt_id);
    let loc = if settings.locale.trim().is_empty() {
        "en_us"
    } else {
        settings.locale.trim()
    };
    write_string(&mut pkt, loc);
    pkt.push(settings.view_distance.clamp(2, 32));
    write_varint(&mut pkt, (settings.chat_mode.min(2)) as i32);
    pkt.push(if settings.chat_colors { 1 } else { 0 });
    pkt.push(settings.displayed_skin_parts & 0x7F);
    write_varint(&mut pkt, if settings.main_hand_left { 0 } else { 1 });
    pkt.push(if settings.enable_text_filtering { 1 } else { 0 });
    pkt.push(if settings.allow_server_listings { 1 } else { 0 });
    write_varint(&mut pkt, (settings.particle_status.min(2)) as i32);
    pkt
}

impl VanillaClientConn {
    /// Send state-aware `ClientInformation` (`0x00` in Configuration, `0x0E`/`0x0C` in Play)
    /// so the server updates view distance, locale, chat colors, skin layers, main hand, and particle status live.
    pub async fn send_client_information(
        &mut self,
        settings: &ClientInfoSettings,
    ) -> Result<(), ProtoError> {
        if self.state != ConnState::Play && self.state != ConnState::Configuration {
            return Ok(());
        }
        let in_config = self.state == ConnState::Configuration;
        let pkt = encode_client_information_for_state(settings, in_config, self.protocol_version);
        self.send_raw(&pkt).await
    }
}


/// N23 (v192): Java 1.21.5+ / 26.4.1 (Protocol 779) `HashedStack` representation for
/// anti-desync `ContainerClick` (`changed_slots` & `carried_item`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashedStack {
    pub item_id: i32,
    pub count: i32,
    pub added_hashes: Vec<(i32, i32)>,
    pub removed_ids: Vec<i32>,
}

impl HashedStack {
    #[inline]
    pub fn simple(item_id: i32, count: i32) -> Self {
        Self {
            item_id,
            count,
            added_hashes: Vec::new(),
            removed_ids: Vec::new(),
        }
    }
}

impl From<SlotItem> for HashedStack {
    #[inline]
    fn from(s: SlotItem) -> Self {
        Self::simple(s.item_id, s.count)
    }
}

fn write_hashed_stack(out: &mut Vec<u8>, protocol_version: i32, item: Option<&HashedStack>) {
    if protocol_version >= 770 {
        match item {
            Some(st) if st.count > 0 => {
                out.push(1);
                write_varint(out, st.item_id);
                write_varint(out, st.count);
                write_varint(out, st.added_hashes.len().min(64) as i32);
                for &(comp_id, crc32c) in st.added_hashes.iter().take(64) {
                    write_varint(out, comp_id);
                    out.extend_from_slice(&crc32c.to_be_bytes());
                }
                write_varint(out, st.removed_ids.len().min(64) as i32);
                for &comp_id in st.removed_ids.iter().take(64) {
                    write_varint(out, comp_id);
                }
            }
            _ => {
                out.push(0);
            }
        }
    } else {
        match item {
            Some(st) if st.count > 0 => {
                write_varint(out, st.count);
                write_varint(out, st.item_id);
                write_varint(out, 0);
                write_varint(out, 0);
            }
            _ => {
                write_varint(out, 0);
            }
        }
    }
}

fn write_slot_item(out: &mut Vec<u8>, protocol_version: i32, item: Option<SlotItem>) {
    if protocol_version >= 770 {
        // 1.21.5+ / 26.4.1 (protocol 779) HashedStack wire format:
        // has_item (bool), [item_id (VarInt), count (VarInt), added_hashes (Map=0), removed_ids (Set=0)]
        match item {
            Some(st) if st.count > 0 => {
                out.push(1);
                write_varint(out, st.item_id);
                write_varint(out, st.count);
                write_varint(out, 0); // added component hashes
                write_varint(out, 0); // removed component IDs
            }
            _ => {
                out.push(0); // empty HashedStack
            }
        }
    } else {
        // 1.21.4 (protocol 769) full Slot wire format:
        // count (VarInt), [item_id (VarInt), added (VarInt), removed (VarInt)]
        match item {
            Some(st) if st.count > 0 => {
                write_varint(out, st.count);
                write_varint(out, st.item_id);
                write_varint(out, 0); // added data components
                write_varint(out, 0); // removed data components
            }
            _ => {
                write_varint(out, 0); // empty slot
            }
        }
    }
}

/// Movement flags byte for Java 1.21.4+ / 26.4.1 `MovePlayer*` C2S packets.
/// Bit 0 (`0x01`) = `on_ground`, bit 1 (`0x02`) = `horizontal_collision`.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MoveFlags {
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

impl MoveFlags {
    #[inline]
    pub const fn to_wire_byte(self) -> u8 {
        (if self.on_ground { 0x01 } else { 0 }) | (if self.horizontal_collision { 0x02 } else { 0 })
    }
}

/// Strictly monotonic sequence counter for block/item prediction confirmation (`UseItem` / `UseItemOn` / `PlayerAction`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SequenceCounter(i32);

impl Default for SequenceCounter {
    fn default() -> Self {
        Self::new()
    }
}

impl SequenceCounter {
    pub const fn new() -> Self {
        Self(0)
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> i32 {
        self.0 = if self.0 == i32::MAX { 1 } else { self.0 + 1 };
        self.0
    }
}

/// Java Play `PlayerCommand` (`ServerboundPlayerCommandPacket`) actions.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum PlayerCommandAction {
    StartSneak = 0,
    StopSneak = 1,
    StopSleeping = 2,
    StartSprint = 3,
    StopSprint = 4,
    StartJumpWithHorse = 5,
    StopJumpWithHorse = 6,
    OpenVehicleInventory = 7,
    StartFallFlying = 8,
}

/// Encode `ConfirmTeleportation` (`0x00`). Protocol >= 779 includes `(x, y, z, yaw, pitch)`.
pub fn encode_confirm_teleport(
    protocol_version: i32,
    teleport_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(40);
    write_varint(&mut pkt, 0x00);
    write_varint(&mut pkt, teleport_id);
    if protocol_version >= 779 {
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
    }
    pkt
}

/// Encode `MovePlayerPos` (`0x1E` on >= 779, `0x1C` on < 779).
pub fn encode_move_player_pos(
    protocol_version: i32,
    x: f64,
    y: f64,
    z: f64,
    flags: MoveFlags,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(26);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x1E } else { 0x1C });
    pkt.extend_from_slice(&x.to_be_bytes());
    pkt.extend_from_slice(&y.to_be_bytes());
    pkt.extend_from_slice(&z.to_be_bytes());
    pkt.push(flags.to_wire_byte());
    pkt
}

/// Encode `MovePlayerPosRot` (`0x1F` on >= 779, `0x1D` on < 779).
pub fn encode_move_player_pos_rot(
    protocol_version: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    flags: MoveFlags,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(34);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x1F } else { 0x1D });
    pkt.extend_from_slice(&x.to_be_bytes());
    pkt.extend_from_slice(&y.to_be_bytes());
    pkt.extend_from_slice(&z.to_be_bytes());
    pkt.extend_from_slice(&yaw.to_be_bytes());
    pkt.extend_from_slice(&pitch.to_be_bytes());
    pkt.push(flags.to_wire_byte());
    pkt
}

/// Encode `MovePlayerRot` (`0x20` on >= 779, `0x1E` on < 779).
pub fn encode_move_player_rot(
    protocol_version: i32,
    yaw: f32,
    pitch: f32,
    flags: MoveFlags,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(10);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x20 } else { 0x1E });
    pkt.extend_from_slice(&yaw.to_be_bytes());
    pkt.extend_from_slice(&pitch.to_be_bytes());
    pkt.push(flags.to_wire_byte());
    pkt
}

/// Encode `MovePlayerStatusOnly` (`0x21` on >= 779, `0x1F` on < 779).
pub fn encode_move_player_status_only(protocol_version: i32, flags: MoveFlags) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(3);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x21 } else { 0x1F });
    pkt.push(flags.to_wire_byte());
    pkt
}

/// Encode `PlayerCommand` (`0x2A` on >= 779, `0x26` on < 779).
pub fn encode_player_command(
    protocol_version: i32,
    entity_id: i32,
    action_id: i32,
    jump_boost: i32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x2A } else { 0x28 });
    write_varint(&mut pkt, entity_id);
    write_varint(&mut pkt, action_id);
    write_varint(&mut pkt, jump_boost);
    pkt
}

/// Encode `UseItem` (`0x43` on >= 779, `0x3D` on < 779) with prediction `sequence`.
pub fn encode_use_item(
    protocol_version: i32,
    hand: i32,
    sequence: i32,
    yaw: f32,
    pitch: f32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(16);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x43 } else { 0x3D });
    write_varint(&mut pkt, hand);
    write_varint(&mut pkt, sequence);
    pkt.extend_from_slice(&yaw.to_be_bytes());
    pkt.extend_from_slice(&pitch.to_be_bytes());
    pkt
}

/// Encode `UseItemOn` (`0x42` on >= 779, `0x38` on < 779) with prediction `sequence`.
#[allow(clippy::too_many_arguments)]
pub fn encode_use_item_on(
    protocol_version: i32,
    hand: i32,
    x: i32,
    y: i32,
    z: i32,
    face: i32,
    cursor: [f32; 3],
    inside_block: bool,
    world_border_hit: bool,
    sequence: i32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(30);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x42 } else { 0x3C });
    write_varint(&mut pkt, hand);
    pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
    write_varint(&mut pkt, face);
    pkt.extend_from_slice(&cursor[0].to_be_bytes());
    pkt.extend_from_slice(&cursor[1].to_be_bytes());
    pkt.extend_from_slice(&cursor[2].to_be_bytes());
    pkt.push(u8::from(inside_block));
    pkt.push(u8::from(world_border_hit));
    write_varint(&mut pkt, sequence);
    pkt
}

/// Encode Java Play `ContainerClick` (`0x12` on protocol >= 779, `0x0F` on < 779).
#[allow(clippy::too_many_arguments)]
pub fn encode_container_click(
    protocol_version: i32,
    window_id: i32,
    state_id: i32,
    slot: i16,
    button: i8,
    mode: i32,
    changed_slots: &[(i16, Option<SlotItem>)],
    carried: Option<SlotItem>,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(24 + changed_slots.len() * 12);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x12 } else { 0x0F });
    write_varint(&mut pkt, window_id);
    write_varint(&mut pkt, state_id);
    pkt.extend_from_slice(&slot.to_be_bytes());
    pkt.push(button as u8);
    write_varint(&mut pkt, mode);
    write_varint(&mut pkt, changed_slots.len().min(128) as i32);
    for &(slot_idx, item) in changed_slots.iter().take(128) {
        pkt.extend_from_slice(&slot_idx.to_be_bytes());
        write_slot_item(&mut pkt, protocol_version, item);
    }
    write_slot_item(&mut pkt, protocol_version, carried);
    pkt
}

/// N22/N23: Encode Java Play `ContainerClick` (`0x12` on >= 779, `0x0F` on < 779) using
/// full `HashedStack` payloads for `changed_slots` and `carried_item`.
#[allow(clippy::too_many_arguments)]
pub fn encode_container_click_hashed(
    protocol_version: i32,
    window_id: i32,
    state_id: i32,
    slot: i16,
    button: i8,
    mode: i32,
    changed_slots: &[(i16, Option<HashedStack>)],
    carried: Option<&HashedStack>,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(24 + changed_slots.len() * 14);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x12 } else { 0x0F });
    write_varint(&mut pkt, window_id);
    write_varint(&mut pkt, state_id);
    pkt.extend_from_slice(&slot.to_be_bytes());
    pkt.push(button as u8);
    write_varint(&mut pkt, mode);
    write_varint(&mut pkt, changed_slots.len().min(128) as i32);
    for (slot_idx, item) in changed_slots.iter().take(128) {
        pkt.extend_from_slice(&slot_idx.to_be_bytes());
        write_hashed_stack(&mut pkt, protocol_version, item.as_ref());
    }
    write_hashed_stack(&mut pkt, protocol_version, carried);
    pkt
}

/// N24: Encode `PlaceRecipe` (`0x27` on >= 779, `0x24` on < 779).
pub fn encode_place_recipe(
    protocol_version: i32,
    window_id: i32,
    recipe_id: i32,
    make_all: bool,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x27 } else { 0x24 });
    write_varint(&mut pkt, window_id);
    write_varint(&mut pkt, recipe_id);
    pkt.push(u8::from(make_all));
    pkt
}

/// N24: Encode `RecipeBookChangeSettings` (`0x2F` on >= 779, `0x2B` on < 779).
/// `book_id`: 0=Crafting, 1=Furnace, 2=BlastFurnace, 3=Smoker.
pub fn encode_recipe_book_change_settings(
    protocol_version: i32,
    book_id: i32,
    open: bool,
    filtered: bool,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x2F } else { 0x2B });
    write_varint(&mut pkt, book_id.clamp(0, 3));
    pkt.push(u8::from(open));
    pkt.push(u8::from(filtered));
    pkt
}

/// F27 (v107): Encode Java Play `CommandSuggestionRequest` (`ServerboundCommandSuggestionPacket`:
/// `0x0E` on protocol >= 779, `0x0B` on < 779) for Tab command/player autocompletion.
pub fn encode_command_suggestion_request(protocol_version: i32, id: i32, text: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12 + text.len());
    write_varint(&mut pkt, if protocol_version >= 779 { 0x0E } else { 0x0B });
    write_varint(&mut pkt, id);
    write_string(&mut pkt, text);
    pkt
}

/// F26 (v106): Encode Java Play `ContainerSlotStateChanged` (`ServerboundContainerSlotStateChangedPacket`:
/// `0x14` on protocol >= 779, `0x11` on < 779) for 1.21+ Crafter 3x3 slot lock/unlock toggles.
/// `new_state_enabled`: `true` = slot unlocked/enabled, `false` = slot locked/disabled.
pub fn encode_container_slot_state_changed(
    protocol_version: i32,
    slot_id: i32,
    window_id: i32,
    new_state_enabled: bool,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x14 } else { 0x11 });
    write_varint(&mut pkt, slot_id);
    write_varint(&mut pkt, window_id);
    pkt.push(u8::from(new_state_enabled));
    pkt
}

/// Encode Java Play `ContainerButtonClick` (`0x11` on protocol >= 779, `0x0E` on < 779)
/// used by Enchanting Table, Loom, Stonecutter, and Lectern screens.
pub fn encode_container_button_click(
    protocol_version: i32,
    window_id: i32,
    button_id: u8,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(10);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x11 } else { 0x0E });
    write_varint(&mut pkt, window_id);
    write_varint(&mut pkt, i32::from(button_id));
    pkt
}

/// Encode Java Play `RenameItem` (`0x31` on protocol >= 779, `0x29` on < 779) for Anvil renaming.
pub fn encode_rename_item(protocol_version: i32, name: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8 + name.len());
    write_varint(&mut pkt, if protocol_version >= 779 { 0x31 } else { 0x29 });
    write_string(&mut pkt, name);
    pkt
}

/// F25 (v105): Encode Java Play `SelectBundleItem` (`ServerboundSelectBundleItemPacket`:
/// `0x03` on protocol >= 779, `0x02` on < 779).
/// `slot_id`: protocol slot index in the open container; `selected_item_index`: `0..len` or `-1` to deselect.
pub fn encode_select_bundle_item(
    protocol_version: i32,
    slot_id: i32,
    selected_item_index: i32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x03 } else { 0x02 });
    write_varint(&mut pkt, slot_id);
    write_varint(&mut pkt, selected_item_index);
    pkt
}

/// Encode Java Play `SelectTrade` (`0x34` on protocol >= 779, `0x2E` on < 779) for Villager trading.
pub fn encode_select_trade(protocol_version: i32, slot: i32) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x34 } else { 0x2E });
    write_varint(&mut pkt, slot);
    pkt
}

/// Encode Java Play `SetBeacon` (`0x35` on protocol >= 779, `0x32` on < 779) with optional primary/secondary effects.
pub fn encode_set_beacon(
    protocol_version: i32,
    primary_effect: Option<i32>,
    secondary_effect: Option<i32>,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(14);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x35 } else { 0x32 });
    match primary_effect {
        Some(id) => {
            pkt.push(1);
            write_varint(&mut pkt, id);
        }
        None => pkt.push(0),
    }
    match secondary_effect {
        Some(id) => {
            pkt.push(1);
            write_varint(&mut pkt, id);
        }
        None => pkt.push(0),
    }
    pkt
}

fn write_varlong(buf: &mut Vec<u8>, mut val: i64) {
    let mut u = val as u64;
    loop {
        if (u & !0x7Fu64) == 0 {
            buf.push(u as u8);
            break;
        }
        buf.push(((u & 0x7F) as u8) | 0x80);
        u >>= 7;
        val = u as i64;
    }
    let _ = val;
}

/// F29 (v109): Encode Java Play `SetCommandBlock` (`ServerboundSetCommandBlockPacket`:
/// `0x37` on protocol >= 779, `0x33` on < 779).
/// `mode`: `0 = Sequence/Chain`, `1 = Auto/Repeating`, `2 = Redstone/Impulse`.
#[allow(clippy::too_many_arguments)]
pub fn encode_set_command_block(
    protocol_version: i32,
    x: i32,
    y: i32,
    z: i32,
    command: &str,
    mode: i32,
    track_output: bool,
    conditional: bool,
    always_active: bool,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(24 + command.len());
    write_varint(&mut pkt, if protocol_version >= 779 { 0x37 } else { 0x33 });
    pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
    write_string(&mut pkt, command);
    write_varint(&mut pkt, mode.clamp(0, 2));
    let mut flags = 0u8;
    if track_output {
        flags |= 0x01;
    }
    if conditional {
        flags |= 0x02;
    }
    if always_active {
        flags |= 0x04;
    }
    pkt.push(flags);
    pkt
}

/// F29 (v109): Payload for Java Play `SetStructureBlock` (`ServerboundSetStructureBlockPacket`).
#[derive(Clone, Debug)]
pub struct StructureBlockUpdate {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// `0 = UpdateData`, `1 = SaveArea`, `2 = LoadArea`, `3 = ScanArea`.
    pub update_type: i32,
    /// `0 = Save`, `1 = Load`, `2 = Corner`, `3 = Data`.
    pub mode: i32,
    pub name: String,
    pub offset: [i8; 3],
    pub size: [i8; 3],
    /// `0 = None`, `1 = LeftRight`, `2 = FrontBack`.
    pub mirror: i32,
    /// `0 = None`, `1 = Clockwise90`, `2 = Clockwise180`, `3 = Counterclockwise90`.
    pub rotation: i32,
    pub metadata: String,
    pub integrity: f32,
    pub seed: i64,
    pub ignore_entities: bool,
    pub show_air: bool,
    pub show_bounding_box: bool,
    pub strict: bool,
}

/// F29 (v109): Encode Java Play `SetStructureBlock` (`ServerboundSetStructureBlockPacket`:
/// `0x3B` on protocol >= 779, `0x37` on < 779).
pub fn encode_set_structure_block(protocol_version: i32, upd: &StructureBlockUpdate) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(48 + upd.name.len() + upd.metadata.len());
    write_varint(&mut pkt, if protocol_version >= 779 { 0x3B } else { 0x37 });
    pkt.extend_from_slice(&pack_block_pos(upd.x, upd.y, upd.z).to_be_bytes());
    write_varint(&mut pkt, upd.update_type.clamp(0, 3));
    write_varint(&mut pkt, upd.mode.clamp(0, 3));
    write_string(&mut pkt, &upd.name);
    pkt.push(upd.offset[0].clamp(-48, 48) as u8);
    pkt.push(upd.offset[1].clamp(-48, 48) as u8);
    pkt.push(upd.offset[2].clamp(-48, 48) as u8);
    pkt.push(upd.size[0].clamp(0, 48) as u8);
    pkt.push(upd.size[1].clamp(0, 48) as u8);
    pkt.push(upd.size[2].clamp(0, 48) as u8);
    write_varint(&mut pkt, upd.mirror.clamp(0, 2));
    write_varint(&mut pkt, upd.rotation.clamp(0, 3));
    write_string(&mut pkt, &upd.metadata);
    pkt.extend_from_slice(&upd.integrity.clamp(0.0, 1.0).to_be_bytes());
    write_varlong(&mut pkt, upd.seed);
    let mut flags = 0u8;
    if upd.ignore_entities {
        flags |= 0x01;
    }
    if upd.show_air {
        flags |= 0x02;
    }
    if upd.show_bounding_box {
        flags |= 0x04;
    }
    if upd.strict {
        flags |= 0x08;
    }
    pkt.push(flags);
    pkt
}

/// N25 (v194): Encode C2S `EditBook` (`0x17` on 779 / `0x15` on 769).
pub fn encode_edit_book(
    protocol_version: i32,
    slot: i32,
    pages: &[String],
    title: Option<&str>,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(32 + pages.iter().map(|p| p.len() + 4).sum::<usize>());
    write_varint(&mut pkt, if protocol_version >= 779 { 0x17 } else { 0x15 });
    write_varint(&mut pkt, slot);
    let capped = pages.len().min(100);
    write_varint(&mut pkt, capped as i32);
    for page in &pages[..capped] {
        write_string(&mut pkt, page);
    }
    match title {
        Some(t) => {
            pkt.push(1);
            write_string(&mut pkt, t);
        }
        None => pkt.push(0),
    }
    pkt
}

/// Java 1.20.3+ / 26.4.1 `ResourcePackResponse` status codes.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum ResourcePackResponseStatus {
    SuccessfullyLoaded = 0,
    Declined = 1,
    FailedDownload = 2,
    Accepted = 3,
    Downloaded = 4,
    InvalidUrl = 5,
    FailedReload = 6,
    Discarded = 7,
}

/// R45: Encode Play `ResourcePackResponse` (`0x32` on protocol >= 779, `0x2D` on < 779).
pub fn encode_resource_pack_response(
    protocol_version: i32,
    uuid: [u8; 16],
    result: i32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(20);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x32 } else { 0x2D });
    pkt.extend_from_slice(&uuid);
    write_varint(&mut pkt, result);
    pkt
}

/// R44: Encode Play `ChatSessionUpdate` (`0x0A` on protocol >= 779, `0x08` on < 779).
pub fn encode_chat_session_update(
    protocol_version: i32,
    session_id: &[u8; 16],
    expires_at_ms: i64,
    public_key_der: &[u8],
    public_key_signature: &[u8],
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(public_key_der.len() + public_key_signature.len() + 40);
    write_varint(&mut pkt, if protocol_version >= 779 { 0x0A } else { 0x08 });
    pkt.extend_from_slice(session_id);
    pkt.extend_from_slice(&expires_at_ms.to_be_bytes());
    write_varint(&mut pkt, public_key_der.len() as i32);
    pkt.extend_from_slice(public_key_der);
    write_varint(&mut pkt, public_key_signature.len() as i32);
    pkt.extend_from_slice(public_key_signature);
    pkt
}

impl VanillaClientConn {
    /// Send `ChunkBatchReceived` (`0x09` in Play) so the vanilla server keeps streaming chunks.
    pub async fn send_chunk_batch_received(
        &mut self,
        chunks_per_tick: f32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(5);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x0B
            } else {
                0x09
            },
        );
        pkt.extend_from_slice(&chunks_per_tick.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// N26 / R44: Send `ChatSessionUpdate` (`0x0A` on 779 / `0x08` on 769) when entering Play with a Mojang certificate.
    pub async fn send_chat_session_update(&mut self) -> Result<(), ProtoError> {
        let Some(cs) = self.chat_session.as_mut() else {
            return Ok(());
        };
        if cs.session_sent {
            return Ok(());
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if cs.expires_at_ms > 0 && now_ms >= cs.expires_at_ms {
            log::warn!(
                "[rc-proto] Mojang chat certificate expired (expires_at_ms={}); skipping ChatSessionUpdate",
                cs.expires_at_ms
            );
            return Ok(());
        }
        let pkt = encode_chat_session_update(
            self.protocol_version,
            &cs.session_id,
            cs.expires_at_ms,
            &cs.public_key_der,
            &cs.public_key_signature,
        );
        cs.session_sent = true;
        self.send_raw(&pkt).await
    }

    /// Record an incoming S2C `PlayerChat` signature into the `LastSeenMessages` tracker.
    pub fn record_incoming_chat_signature(&mut self, sig: [u8; 256]) {
        if let Some(cs) = self.chat_session.as_mut() {
            cs.push_last_seen(sig);
        }
    }

    /// Send `ServerboundChatAck` (`0x05` on 779 / `0x04` on 769) to acknowledge accumulated incoming chat messages.
    pub async fn send_chat_ack(&mut self, offset: i32) -> Result<(), ProtoError> {
        if offset <= 0 {
            return Ok(());
        }
        let mut pkt = Vec::with_capacity(8);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x05
            } else {
                0x04
            },
        );
        write_varint(&mut pkt, offset);
        if let Some(cs) = self.chat_session.as_mut() {
            cs.last_seen_offset = cs.last_seen_offset.saturating_sub(offset).max(0);
        }
        self.send_raw(&pkt).await
    }

    /// Send a chat message (`0x09` on 779 / `0x07` on 769).
    /// N26 / R44: Automatically signs with RSA-2048 SHA-256 + `salt` + `timestamp` + `LastSeenMessages`
    /// when a Mojang chat certificate is active, falling back to unsigned mode offline.
    pub async fn send_chat_message(&mut self, msg: &str) -> Result<(), ProtoError> {
        let needs_session = self
            .chat_session
            .as_ref()
            .is_some_and(|cs| !cs.session_sent);
        if needs_session {
            self.send_chat_session_update().await?;
        }
        let mut pkt = Vec::with_capacity(msg.len() + 300);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x09
            } else {
                0x07
            },
        );
        write_string(&mut pkt, msg);

        if let Some(cs) = self.chat_session.as_mut() {
            let timestamp_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let mut salt_bytes = [0u8; 8];
            let _ = crate::crypto::fill_os_random(&mut salt_bytes);
            let salt = i64::from_be_bytes(salt_bytes);

            if let Ok(fixed) = crate::crypto::sign_chat_message_payload(
                &cs.private_key,
                &cs.sender_uuid,
                &cs.session_id,
                cs.message_index,
                salt,
                timestamp_ms / 1000,
                msg,
                &cs.last_seen_signatures,
            ) {
                let last_seen_count = cs.last_seen_signatures.len().min(20);
                let mut ack_bitset = [0u8; 3];
                for i in 0..last_seen_count {
                    ack_bitset[i / 8] |= 1u8 << (i % 8);
                }
                pkt.extend_from_slice(&timestamp_ms.to_be_bytes());
                pkt.extend_from_slice(&salt.to_be_bytes());
                pkt.push(1); // has_signature = true
                let ack_offset = cs.last_seen_offset;
                pkt.extend_from_slice(&fixed);
                write_varint(&mut pkt, ack_offset);
                pkt.extend_from_slice(&ack_bitset);
                if self.protocol_version >= 770 {
                    // Java 1.21.5+ / 26.4.1 LastSeenMessages.Update trailing checksum byte
                    pkt.push(0u8);
                }
                cs.message_index = cs.message_index.saturating_add(1);
                // Vanilla tracks incoming S2C PlayerChat signatures, NOT our own outgoing signatures.
                cs.last_seen_offset = 0;
                return self.send_raw(&pkt).await;
            }
        }

        // Offline / unauthenticated fallback: unsigned chat packet
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        pkt.extend_from_slice(&[0u8; 3]);
        if self.protocol_version >= 770 {
            pkt.push(0u8);
        }
        self.send_raw(&pkt).await
    }

    /// N27 (v196): Send Play `AcknowledgeConfiguration` (`0x0F` on 779 / `0x0C` on 769) before re-entering Configuration.
    pub async fn send_acknowledge_configuration(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(2);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x0F
            } else {
                0x0C
            },
        );
        self.send_raw(&pkt).await
    }

    /// N25 (v194): Send Play `EditBook` (`0x17` on 779 / `0x15` on 769) with slot, pages, and optional signing title.
    pub async fn send_edit_book(
        &mut self,
        slot: i32,
        pages: &[String],
        title: Option<&str>,
    ) -> Result<(), ProtoError> {
        let pkt = encode_edit_book(self.protocol_version, slot, pages, title);
        self.send_raw(&pkt).await
    }

    /// Send a slash command without leading `/` (`0x05` in Play).
    pub async fn send_chat_command(&mut self, cmd: &str) -> Result<(), ProtoError> {
        let clean = cmd.strip_prefix('/').unwrap_or(cmd);
        let mut pkt = Vec::with_capacity(clean.len() + 8);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x07
            } else {
                0x05
            },
        );
        write_string(&mut pkt, clean);
        self.send_raw(&pkt).await
    }

    /// Send `ConfirmTeleportation` (`0x00` in Play).
    /// On Java `26.4.1` (protocol >= 779), includes `(teleport_id, x, y, z, yaw, pitch)`.
    pub async fn send_confirm_teleport_pos(
        &mut self,
        teleport_id: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_confirm_teleport(self.protocol_version, teleport_id, x, y, z, yaw, pitch);
        self.send_raw(&pkt).await
    }

    /// Send `ConfirmTeleportation` (`0x00` in Play) with zeroed position fallback.
    pub async fn send_confirm_teleport(&mut self, teleport_id: i32) -> Result<(), ProtoError> {
        self.send_confirm_teleport_pos(teleport_id, 0.0, 0.0, 0.0, 0.0, 0.0)
            .await
    }

    /// Encode Play `Pong` (`0x2D` on 26.4.1 / protocol 779, `0x2A` on 1.21.4 / protocol 769).
    pub fn encode_play_pong(protocol_version: i32, id: i32) -> Vec<u8> {
        let mut pkt = Vec::with_capacity(6);
        write_varint(&mut pkt, if protocol_version >= 779 { 0x2D } else { 0x2B });
        pkt.extend_from_slice(&id.to_be_bytes());
        pkt
    }

    /// Send Play `Pong` response to S2C `Ping` (`0x3F` on 779 / `0x36` on 769).
    pub async fn send_play_pong(&mut self, id: i32) -> Result<(), ProtoError> {
        let pkt = Self::encode_play_pong(self.protocol_version, id);
        self.send_raw(&pkt).await
    }

    /// Send Play `KeepAlive` acknowledgment (`0x1A`).
    pub async fn send_keep_alive(&mut self, id: i64) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(9);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x1C
            } else {
                0x1A
            },
        );
        pkt.extend_from_slice(&id.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send `SetPlayerPositionAndRotation` (`0x1D` in Play).
    pub async fn send_player_move_look(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) -> Result<(), ProtoError> {
        self.send_player_move_look_flags(x, y, z, yaw, pitch, on_ground, false)
            .await
    }

    /// Send `SetPlayerPositionAndRotation` with explicit `on_ground` + `horizontal_collision` flags.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_player_move_look_flags(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
        horizontal_collision: bool,
    ) -> Result<(), ProtoError> {
        let flags = MoveFlags {
            on_ground,
            horizontal_collision,
        };
        let pkt = encode_move_player_pos_rot(self.protocol_version, x, y, z, yaw, pitch, flags);
        self.send_raw(&pkt).await
    }

    /// Send `MovePlayerPos` with explicit `on_ground` + `horizontal_collision` flags.
    pub async fn send_move_player_pos(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        flags: MoveFlags,
    ) -> Result<(), ProtoError> {
        let pkt = encode_move_player_pos(self.protocol_version, x, y, z, flags);
        self.send_raw(&pkt).await
    }

    /// Send `MovePlayerPosRot` with explicit `on_ground` + `horizontal_collision` flags.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_move_player_pos_rot(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: MoveFlags,
    ) -> Result<(), ProtoError> {
        let pkt = encode_move_player_pos_rot(self.protocol_version, x, y, z, yaw, pitch, flags);
        self.send_raw(&pkt).await
    }

    /// Send `MovePlayerRot` with explicit flags.
    pub async fn send_move_player_rot(
        &mut self,
        yaw: f32,
        pitch: f32,
        flags: MoveFlags,
    ) -> Result<(), ProtoError> {
        let pkt = encode_move_player_rot(self.protocol_version, yaw, pitch, flags);
        self.send_raw(&pkt).await
    }

    /// Send `MovePlayerStatusOnly` with explicit flags.
    pub async fn send_move_player_status_only(
        &mut self,
        flags: MoveFlags,
    ) -> Result<(), ProtoError> {
        let pkt = encode_move_player_status_only(self.protocol_version, flags);
        self.send_raw(&pkt).await
    }

    /// Send `PlayerAction` (digging start=0, finish=2) (`0x25` in Play).
    pub async fn send_player_dig(
        &mut self,
        status: i32,
        x: i32,
        y: i32,
        z: i32,
        face: u8,
        sequence: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(18);
        let wire_status = if self.protocol_version >= 779 {
            // 26.4.1 Action enum: 0=START, 1=CHANGE_DIR, 2=ABORT, 3=STOP
            match status {
                1 => 2,
                2 => 3,
                other => other,
            }
        } else {
            status
        };
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x29
            } else {
                0x27
            },
        );
        write_varint(&mut pkt, wire_status);
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(face);
        write_varint(&mut pkt, sequence);
        self.send_raw(&pkt).await
    }

    /// Send `ClientCommand` (`0x0A` in Play): `0` = Perform Respawn, `1` = Request Stats.
    pub async fn send_client_command(&mut self, action_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x0C
            } else {
                0x0A
            },
        );
        write_varint(&mut pkt, action_id);
        self.send_raw(&pkt).await
    }

    /// Send `Interact` (`0x16` in Play): attack (`attack=true`, type=1) or interact (type=0).
    pub async fn send_interact_entity(
        &mut self,
        entity_id: i32,
        attack: bool,
        sneaking: bool,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        if self.protocol_version >= 779 && attack {
            // Java 26.4.1 (protocol 779): dedicated `minecraft:attack` (0x01, VarInt entity_id)
            write_varint(&mut pkt, 0x01);
            write_varint(&mut pkt, entity_id);
        } else {
            write_varint(
                &mut pkt,
                if self.protocol_version >= 779 {
                    0x1A
                } else {
                    0x16
                },
            );
            write_varint(&mut pkt, entity_id);
            write_varint(&mut pkt, if attack { 1 } else { 0 });
            if !attack {
                write_varint(&mut pkt, 0); // main hand
            }
            pkt.push(u8::from(sneaking));
        }
        self.send_raw(&pkt).await
    }

    /// Send `PlayerCommand` (`0x26` on 1.21.4, `0x2A` on 26.4.1+): 0=StartSneak, 1=StopSneak, 3=StartSprint, 4=StopSprint.
    pub async fn send_player_command(
        &mut self,
        entity_id: i32,
        action_id: i32,
    ) -> Result<(), ProtoError> {
        self.send_player_command_with_jump(entity_id, action_id, 0)
            .await
    }

    /// N18 (v187): Send `PlayerCommand` with explicit `jump_boost` (`0..=100` for `StartRidingJump`).
    pub async fn send_player_command_with_jump(
        &mut self,
        entity_id: i32,
        action_id: i32,
        jump_boost: i32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_player_command(self.protocol_version, entity_id, action_id, jump_boost);
        self.send_raw(&pkt).await
    }

    /// Send `SetCarriedItem` (`0x2F` in Play): sync active hotbar slot `0..=8`.
    pub async fn send_set_carried_item(&mut self, slot: u16) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x36
            } else {
                0x2F
            },
        );
        pkt.extend_from_slice(&(slot.min(8) as i16).to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send `PlayerLoaded` (`0x2C` in Play on `26.4.1+`).
    pub async fn send_player_loaded(&mut self) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            self.send_raw(&[0x2C]).await?;
        } else if self.protocol_version >= 769 {
            self.send_raw(&[0x2A]).await?;
        }
        Ok(())
    }

    /// Send `ClientTickEnd` (`0x0D` in Play on `26.4.1+`) so the server resets per-tick movement tracking.
    pub async fn send_client_tick_end(&mut self) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            self.send_raw(&[0x0D]).await?;
        }
        Ok(())
    }

    /// Encode Java Play `Swing` (`0x3F` on 26.4.1 / protocol 779, `0x36` on 1.21.4 / protocol 769).
    pub fn encode_swing(protocol_version: i32, main_hand: bool) -> Vec<u8> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if protocol_version >= 779 { 0x3F } else { 0x3A });
        write_varint(&mut pkt, if main_hand { 0 } else { 1 });
        pkt
    }

    /// Encode Java Play `MoveVehicle` (`0x22` on 779, `0x1E` on 769) including mandatory `on_ground: bool`.
    pub fn encode_move_vehicle(
        protocol_version: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) -> Vec<u8> {
        let mut pkt = Vec::with_capacity(36);
        write_varint(&mut pkt, if protocol_version >= 779 { 0x22 } else { 0x20 });
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        pkt.push(u8::from(on_ground));
        pkt
    }

    /// Send Java `PlayerAction` status=5 (`ReleaseUseItem`) for bow release, eating stop, shield lower.
    pub async fn send_release_use_item(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x29
            } else {
                0x27
            },
        );
        write_varint(&mut pkt, if self.protocol_version >= 779 { 6 } else { 5 });
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        self.send_raw(&pkt).await
    }

    pub async fn send_swing(&mut self, main_hand: bool) -> Result<(), ProtoError> {
        let pkt = Self::encode_swing(self.protocol_version, main_hand);
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` status=6 (`SwapItemWithOffhand`, `F` key) (`0x25` in Play).
    pub async fn send_swap_offhand(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x29
            } else {
                0x27
            },
        );
        write_varint(&mut pkt, if self.protocol_version >= 779 { 8 } else { 6 }); // SwapItemWithOffhand
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0); // face
        write_varint(&mut pkt, 0); // sequence
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClick` with full changed-slot map and carried cursor stack.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_container_click_ex(
        &mut self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
        changed_slots: &[(i16, Option<HashedStack>)],
        carried: Option<&HashedStack>,
    ) -> Result<(), ProtoError> {
        let pkt = encode_container_click_hashed(
            self.protocol_version,
            window_id,
            state_id,
            slot,
            button,
            mode,
            changed_slots,
            carried,
        );
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClick` (`0x0F` / `0x12` in Play) for server chests & custom plugin GUIs.
    pub async fn send_container_click(
        &mut self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> Result<(), ProtoError> {
        self.send_container_click_ex(window_id, state_id, slot, button, mode, &[], None)
            .await
    }

    /// F26 (v106): Send Java `ContainerSlotStateChanged` (`0x14` on 779 / `0x11` on 769) for Crafter slot locking.
    pub async fn send_container_slot_state_changed(
        &mut self,
        slot_id: i32,
        window_id: i32,
        new_state_enabled: bool,
    ) -> Result<(), ProtoError> {
        let pkt = encode_container_slot_state_changed(
            self.protocol_version,
            slot_id,
            window_id,
            new_state_enabled,
        );
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClose` (`0x10` in Play).
    pub async fn send_container_close(&mut self, window_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(6);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x13
            } else {
                0x10
            },
        );
        write_varint(&mut pkt, window_id);
        self.send_raw(&pkt).await
    }

    /// F27 (v107): Send Java `CommandSuggestionRequest` (`0x0E` on 779 / `0x0B` on 769) for Tab completion.
    pub async fn send_command_suggestion_request(
        &mut self,
        id: i32,
        text: &str,
    ) -> Result<(), ProtoError> {
        let pkt = encode_command_suggestion_request(self.protocol_version, id, text);
        self.send_raw(&pkt).await
    }

    /// Send Java `CookieResponse` (`0x01` in Configuration, `0x13` on 769 / `0x15` on 779 Play).
    pub async fn send_cookie_response(
        &mut self,
        key: &str,
        payload: Option<&[u8]>,
    ) -> Result<(), ProtoError> {
        let resp = encode_cookie_response(
            self.protocol_version,
            matches!(self.state, ConnState::Configuration),
            key,
            payload,
        )?;
        self.send_raw(&resp).await
    }

    /// Send Java `CustomPayload` (`0x02` in Configuration, `0x14` on 769 / `0x16` on 779 Play).
    pub async fn send_custom_payload(
        &mut self,
        channel: &str,
        data: &[u8],
    ) -> Result<(), ProtoError> {
        let pkt = encode_custom_payload(
            self.protocol_version,
            matches!(self.state, ConnState::Configuration),
            channel,
            data,
        );
        self.send_raw(&pkt).await
    }

    /// Send Java `minecraft:brand` plugin message identifying this client (at most once per connection,
    /// since Mojang 26.4.1 rejects duplicate brand packets with `Brand already set`).
    pub async fn send_client_brand(&mut self, brand: &str) -> Result<(), ProtoError> {
        if self.brand_sent {
            return Ok(());
        }
        let pkt = encode_client_brand(
            self.protocol_version,
            matches!(self.state, ConnState::Configuration),
            brand,
        );
        self.send_raw(&pkt).await?;
        self.brand_sent = true;
        Ok(())
    }

    /// Send Java `ResourcePackResponse` (`0x32` on 779 / `0x2D` on 769):
    /// 0=SuccessfullyLoaded, 1=Declined, 2=FailedDownload, 3=Accepted, 4=Downloaded, 5=InvalidUrl, 6=FailedReload, 7=Discarded.
    pub async fn send_resource_pack_response(
        &mut self,
        uuid: [u8; 16],
        result: i32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_resource_pack_response(self.protocol_version, uuid, result);
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAbilities` (`0x27` in Play): flags bit 0x02 = is_flying.
    pub async fn send_player_abilities(&mut self, flying: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x28
            } else {
                0x26
            },
        );
        pkt.push(if flying { 0x02 } else { 0x00 });
        self.send_raw(&pkt).await
    }

    /// Send Java `UseItem` (`0x3D` in Play) for eating, bow draw, shield raise, ender pearl.
    pub async fn send_use_item(
        &mut self,
        hand: i32,
        seq: i32,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_use_item(self.protocol_version, hand, seq, yaw, pitch);
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` (`0x29` on 779 / `0x25` on 769) drop item: status 3 = whole stack (`Ctrl+Q`), 4 = single (`Q`).
    pub async fn send_drop_item(&mut self, entire_stack: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(16);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x29
            } else {
                0x27
            },
        );
        let drop_action = if self.protocol_version >= 779 {
            if entire_stack { 4 } else { 5 }
        } else {
            if entire_stack { 3 } else { 4 }
        };
        write_varint(&mut pkt, drop_action);
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        self.send_raw(&pkt).await
    }

    /// F29 (v109): Send Java `SetCommandBlock` (`0x37` on >=779, `0x33` on <779).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_set_command_block(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        command: &str,
        mode: i32,
        track_output: bool,
        conditional: bool,
        always_active: bool,
    ) -> Result<(), ProtoError> {
        let pkt = encode_set_command_block(
            self.protocol_version,
            x,
            y,
            z,
            command,
            mode,
            track_output,
            conditional,
            always_active,
        );
        self.send_raw(&pkt).await
    }

    /// F29 (v109): Send Java `SetStructureBlock` (`0x3B` on >=779, `0x37` on <779).
    pub async fn send_set_structure_block(
        &mut self,
        update: &StructureBlockUpdate,
    ) -> Result<(), ProtoError> {
        let pkt = encode_set_structure_block(self.protocol_version, update);
        self.send_raw(&pkt).await
    }

    /// Send Java `SignUpdate` (`0x35` in Play) with 4 edited sign lines.
    pub async fn send_sign_update(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        is_front: bool,
        lines: [&str; 4],
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(64);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x3E
            } else {
                0x35
            },
        );
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(if is_front { 1 } else { 0 });
        for line in lines {
            write_string(&mut pkt, line);
        }
        self.send_raw(&pkt).await
    }

    /// Send Java `RenameItem` (`0x29` / `0x31` in Play) for Anvil item renaming.
    pub async fn send_rename_item(&mut self, name: &str) -> Result<(), ProtoError> {
        let pkt = encode_rename_item(self.protocol_version, name);
        self.send_raw(&pkt).await
    }

    /// Send Java `MoveVehicle` (`0x22` on 779 / `0x1E` on 769) when riding a boat/minecart/mount.
    pub async fn send_move_vehicle(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), ProtoError> {
        let pkt = Self::encode_move_vehicle(self.protocol_version, x, y, z, yaw, pitch, true);
        self.send_raw(&pkt).await
    }

    /// Send Java `PaddleBoat` (`0x23` on 779 / `0x1F` on 769).
    pub async fn send_paddle_boat(&mut self, left: bool, right: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x23
            } else {
                0x21
            },
        );
        pkt.push(u8::from(left));
        pkt.push(u8::from(right));
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerInput` (`0x2B` on 779 / `0x28` on 769): bitflags (0x01=fwd, 0x02=back, 0x04=left, 0x08=right, 0x10=jump, 0x20=sneak, 0x40=sprint).
    pub async fn send_player_input(&mut self, flags: u8) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x2B
            } else {
                0x29
            },
        );
        pkt.push(flags);
        self.send_raw(&pkt).await
    }

    /// Send Java `PickItemFromBlock` (`0x20` in Play) on middle-click.
    pub async fn send_pick_item_from_block(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        include_data: bool,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(
            &mut pkt,
            if self.protocol_version >= 779 {
                0x24
            } else {
                0x22
            },
        );
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(u8::from(include_data));
        self.send_raw(&pkt).await
    }

    /// Send `ContainerButtonClick` (`0x11` on 779 / `0x0E` on 769) for Enchanting Table, Loom, Stonecutter & Lectern.
    pub async fn send_container_button_click(
        &mut self,
        window_id: i32,
        button_id: u8,
    ) -> Result<(), ProtoError> {
        let pkt = encode_container_button_click(self.protocol_version, window_id, button_id);
        self.send_raw(&pkt).await
    }

    /// Send `EnchantItem` / `ContainerButtonClick` when clicking one of the 3 enchanting table tiers (button 0..=2).
    pub async fn send_enchant_item(
        &mut self,
        window_id: i32,
        button_id: u8,
    ) -> Result<(), ProtoError> {
        self.send_container_button_click(window_id, button_id).await
    }

    /// F25 (v105): Send `SelectBundleItem` (`0x03` on 779 / `0x02` on 769) when scrolling a hovered Bundle slot.
    pub async fn send_select_bundle_item(
        &mut self,
        slot_id: i32,
        selected_item_index: i32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_select_bundle_item(self.protocol_version, slot_id, selected_item_index);
        self.send_raw(&pkt).await
    }

    /// Send `SelectTrade` (`0x34` on 779 / `0x2E` on 769) when picking a villager trade offer index.
    pub async fn send_select_trade(&mut self, slot: i32) -> Result<(), ProtoError> {
        let pkt = encode_select_trade(self.protocol_version, slot);
        self.send_raw(&pkt).await
    }

    /// Send `SetBeacon` (`0x35` on 779 / `0x32` on 769) to select primary & secondary Beacon effects.
    pub async fn send_set_beacon(
        &mut self,
        primary_effect: Option<i32>,
        secondary_effect: Option<i32>,
    ) -> Result<(), ProtoError> {
        let pkt = encode_set_beacon(self.protocol_version, primary_effect, secondary_effect);
        self.send_raw(&pkt).await
    }

    pub async fn send_place_recipe(
        &mut self,
        window_id: i32,
        recipe_id: i32,
        make_all: bool,
    ) -> Result<(), ProtoError> {
        let pkt = encode_place_recipe(self.protocol_version, window_id, recipe_id, make_all);
        self.send_raw(&pkt).await
    }

    pub async fn send_recipe_book_change_settings(
        &mut self,
        book_id: i32,
        open: bool,
        filtered: bool,
    ) -> Result<(), ProtoError> {
        let pkt =
            encode_recipe_book_change_settings(self.protocol_version, book_id, open, filtered);
        self.send_raw(&pkt).await
    }

    /// Send `UseItemOn` block placement (`0x38` in Play).
    pub async fn send_use_item_on(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        face: i32,
        sequence: i32,
    ) -> Result<(), ProtoError> {
        let pkt = encode_use_item_on(
            self.protocol_version,
            0,
            x,
            y,
            z,
            face,
            [0.5, 0.5, 0.5],
            false,
            false,
            sequence,
        );
        self.send_raw(&pkt).await
    }
}

#[cfg(test)]
mod select_bundle_item_tests {
    use super::encode_select_bundle_item;
    use crate::read_varint;

    #[test]
    fn encode_select_bundle_item_matches_769_and_779_wire_format() {
        let pkt_769 = encode_select_bundle_item(769, 36, 2);
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 0x02);
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 36);
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 2);
        assert_eq!(off, pkt_769.len());

        let pkt_779 = encode_select_bundle_item(779, 9, -1);
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 0x03);
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 9);
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), -1);
        assert_eq!(off, pkt_779.len());
    }
}

#[cfg(test)]
mod crafter_and_recipe_book_packet_tests {
    use super::{
        encode_container_slot_state_changed, encode_place_recipe,
        encode_recipe_book_change_settings,
    };
    use crate::read_varint;

    #[test]
    fn encode_crafter_slot_state_changed_matches_769_and_779_wire_format() {
        let pkt_769 = encode_container_slot_state_changed(769, 4, 2, false);
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 0x11);
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 4);
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 2);
        assert_eq!(pkt_769[off], 0);
        assert_eq!(off + 1, pkt_769.len());

        let pkt_779 = encode_container_slot_state_changed(779, 8, 5, true);
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 0x14);
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 8);
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 5);
        assert_eq!(pkt_779[off], 1);
        assert_eq!(off + 1, pkt_779.len());
    }

    #[test]
    fn encode_recipe_book_filter_and_place_recipe_packets() {
        let filter_pkt = encode_recipe_book_change_settings(779, 1, true, true);
        let mut off = 0usize;
        assert_eq!(read_varint(&filter_pkt, &mut off).unwrap(), 0x2F);
        assert_eq!(read_varint(&filter_pkt, &mut off).unwrap(), 1);
        assert_eq!(filter_pkt[off], 1);
        assert_eq!(filter_pkt[off + 1], 1);

        let place_pkt = encode_place_recipe(779, 3, 42, true);
        let mut off = 0usize;
        assert_eq!(read_varint(&place_pkt, &mut off).unwrap(), 0x27);
        assert_eq!(read_varint(&place_pkt, &mut off).unwrap(), 3);
        assert_eq!(read_varint(&place_pkt, &mut off).unwrap(), 42);
        assert_eq!(place_pkt[off], 1);
    }
}

#[cfg(test)]
mod command_suggestion_send_tests {
    use super::encode_command_suggestion_request;
    use crate::{read_string, read_varint};

    #[test]
    fn encode_command_suggestion_request_uses_0x0e_on_779_and_0x0b_on_769() {
        let pkt_769 = encode_command_suggestion_request(769, 7, "/tp Al");
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 0x0B);
        assert_eq!(read_varint(&pkt_769, &mut off).unwrap(), 7);
        assert_eq!(read_string(&pkt_769, &mut off, 256).unwrap(), "/tp Al");
        assert_eq!(off, pkt_769.len());

        let pkt_779 = encode_command_suggestion_request(779, 12, "/gamemode ");
        let mut off = 0usize;
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 0x0E);
        assert_eq!(read_varint(&pkt_779, &mut off).unwrap(), 12);
        assert_eq!(read_string(&pkt_779, &mut off, 256).unwrap(), "/gamemode ");
        assert_eq!(off, pkt_779.len());
    }
}

#[cfg(test)]
mod f29_block_editor_packet_tests {
    use super::*;

    #[test]
    fn set_command_block_encodes_id_pos_command_mode_and_flags() {
        let pkt = encode_set_command_block(779, 10, 64, -5, "say hi", 1, true, false, true);
        assert_eq!(pkt[0], 0x37);
        assert_eq!(*pkt.last().unwrap(), 0x05); // track_output (0x01) | always_active (0x04)
        let pkt_769 =
            encode_set_command_block(769, 0, 64, 0, "time set day", 2, false, true, false);
        assert_eq!(pkt_769[0], 0x33);
        assert_eq!(*pkt_769.last().unwrap(), 0x02); // conditional
    }

    #[test]
    fn set_structure_block_encodes_id_and_flags() {
        let upd = StructureBlockUpdate {
            x: 1,
            y: 70,
            z: 2,
            update_type: 1,
            mode: 0,
            name: "minecraft:house".to_owned(),
            offset: [0, 1, 0],
            size: [8, 6, 8],
            mirror: 0,
            rotation: 1,
            metadata: String::new(),
            integrity: 1.0,
            seed: 0,
            ignore_entities: true,
            show_air: false,
            show_bounding_box: true,
            strict: false,
        };
        let pkt = encode_set_structure_block(779, &upd);
        assert_eq!(pkt[0], 0x3B);
        assert_eq!(*pkt.last().unwrap(), 0x05); // ignore_entities | show_bounding_box
        let pkt_769 = encode_set_structure_block(769, &upd);
        assert_eq!(pkt_769[0], 0x37);
    }
}

/// F35 (v115): Canonical RustCraft brand reported on `minecraft:brand`.
pub const CLIENT_BRAND: &str = "rustcraft";

/// Vanilla Java 1.20.5–26.4.1 maximum cookie payload size in bytes (5 KiB).
pub const MAX_COOKIE_PAYLOAD_BYTES: usize = 5120;

/// F35 (v115): Pure wire encoder for `CookieResponse` (`0x01` Config / `0x13` Play 769 / `0x15` Play 779).
pub fn encode_cookie_response(
    protocol_version: i32,
    in_configuration: bool,
    key: &str,
    payload: Option<&[u8]>,
) -> Result<Vec<u8>, ProtoError> {
    if let Some(bytes) = payload {
        if bytes.len() > MAX_COOKIE_PAYLOAD_BYTES {
            return Err(ProtoError::Io(format!(
                "CookieResponse payload for '{key}' exceeds {MAX_COOKIE_PAYLOAD_BYTES}B limit ({}B)",
                bytes.len()
            )));
        }
    }
    let pid = if in_configuration {
        0x01
    } else if protocol_version >= 779 {
        0x15
    } else {
        0x13
    };
    let extra = payload.map(|p| p.len() + 5).unwrap_or(1);
    let mut resp = Vec::with_capacity(key.len() + extra + 6);
    write_varint(&mut resp, pid);
    write_string(&mut resp, key);
    match payload {
        Some(bytes) => {
            resp.push(1);
            write_varint(&mut resp, bytes.len() as i32);
            resp.extend_from_slice(bytes);
        }
        None => resp.push(0),
    }
    Ok(resp)
}

/// F35 (v115): Pure wire encoder for `CustomPayload` (`0x02` Config / `0x14` Play 769 / `0x16` Play 779).
pub fn encode_custom_payload(
    protocol_version: i32,
    in_configuration: bool,
    channel: &str,
    data: &[u8],
) -> Vec<u8> {
    let pid = if in_configuration {
        0x02
    } else if protocol_version >= 779 {
        0x16
    } else {
        0x14
    };
    let mut pkt = Vec::with_capacity(channel.len() + data.len() + 8);
    write_varint(&mut pkt, pid);
    write_string(&mut pkt, channel);
    pkt.extend_from_slice(data);
    pkt
}

/// F35 (v115): Pure wire encoder for `minecraft:brand` plugin message.
pub fn encode_client_brand(protocol_version: i32, in_configuration: bool, brand: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(brand.len() + 5);
    write_string(&mut payload, brand);
    encode_custom_payload(
        protocol_version,
        in_configuration,
        "minecraft:brand",
        &payload,
    )
}

#[cfg(test)]
mod f35_cookie_brand_send_tests {
    use super::*;
    use crate::{read_string, read_varint};

    #[test]
    fn encodes_cookie_response_across_config_and_play_versions() {
        let cfg_some = encode_cookie_response(779, true, "proxy:node", Some(b"eu1")).unwrap();
        let mut off = 0usize;
        assert_eq!(read_varint(&cfg_some, &mut off).unwrap(), 0x01);
        assert_eq!(read_string(&cfg_some, &mut off, 256).unwrap(), "proxy:node");
        assert_eq!(cfg_some[off], 1);
        off += 1;
        assert_eq!(read_varint(&cfg_some, &mut off).unwrap(), 3);
        assert_eq!(&cfg_some[off..], b"eu1");

        let play_769_none = encode_cookie_response(769, false, "proxy:missing", None).unwrap();
        let mut off2 = 0usize;
        assert_eq!(read_varint(&play_769_none, &mut off2).unwrap(), 0x13);
        assert_eq!(
            read_string(&play_769_none, &mut off2, 256).unwrap(),
            "proxy:missing"
        );
        assert_eq!(play_769_none[off2], 0);
        assert_eq!(off2 + 1, play_769_none.len());

        let play_779_some = encode_cookie_response(779, false, "proxy:node", Some(b"us2")).unwrap();
        let mut off3 = 0usize;
        assert_eq!(read_varint(&play_779_some, &mut off3).unwrap(), 0x15);

        let oversized = vec![0xAAu8; MAX_COOKIE_PAYLOAD_BYTES + 1];
        assert!(encode_cookie_response(779, false, "proxy:big", Some(&oversized)).is_err());
    }

    #[test]
    fn encodes_minecraft_brand_as_rustcraft() {
        assert_eq!(CLIENT_BRAND, "rustcraft");
        for (proto, in_cfg, expected_pid) in
            [(779, true, 0x02), (769, false, 0x14), (779, false, 0x16)]
        {
            let pkt = encode_client_brand(proto, in_cfg, CLIENT_BRAND);
            let mut off = 0usize;
            assert_eq!(read_varint(&pkt, &mut off).unwrap(), expected_pid);
            assert_eq!(read_string(&pkt, &mut off, 256).unwrap(), "minecraft:brand");
            assert_eq!(read_string(&pkt, &mut off, 256).unwrap(), "rustcraft");
            assert_eq!(off, pkt.len());
        }
    }
}

#[cfg(test)]
mod client_info_v11_tests {
    use super::*;
    use crate::{read_string, read_varint};

    #[test]
    fn encode_client_information_roundtrips_settings() {
        let cfg = ClientInfoSettings {
            locale: "zh_cn".to_owned(),
            view_distance: 16,
            chat_mode: 1,
            chat_colors: false,
            displayed_skin_parts: 0x55,
            main_hand_left: true,
            enable_text_filtering: false,
            allow_server_listings: true,
            particle_status: 2,
        };
        let pkt = encode_client_information(&cfg);
        let mut c = 0usize;
        assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0x00);
        assert_eq!(read_string(&pkt, &mut c, 16).unwrap(), "zh_cn");
        assert_eq!(pkt[c], 16);
        c += 1;
        assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1);
        assert_eq!(pkt[c], 0);
        c += 1;
        assert_eq!(pkt[c], 0x55);
        c += 1;
        assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0); // left hand = 0
        assert_eq!(pkt[c], 0);
        c += 1;
        assert_eq!(pkt[c], 1);
        c += 1;
        assert_eq!(read_varint(&pkt, &mut c).unwrap(), 2);
        assert_eq!(c, pkt.len());

        // Play-state packet ID must not collide with ConfirmTeleportation (0x00)
        let pkt_play_779 = encode_client_information_for_state(&cfg, false, 779);
        let mut c2 = 0usize;
        assert_eq!(read_varint(&pkt_play_779, &mut c2).unwrap(), 0x0E);
        let pkt_play_769 = encode_client_information_for_state(&cfg, false, 769);
        let mut c3 = 0usize;
        assert_eq!(read_varint(&pkt_play_769, &mut c3).unwrap(), 0x0C);
    }

    #[test]
    fn protocol_779_resource_pack_pop_routes_to_remove_pack_not_reset_score() {
        let ev = VanillaClientConn::parse_play_event_779(0x52, &[0x00])
            .expect("decode 0x52 pop-all")
            .expect("some");
        assert!(matches!(ev, crate::WorldEvent::ResourcePackPop { uuid: None }));
    }
}
