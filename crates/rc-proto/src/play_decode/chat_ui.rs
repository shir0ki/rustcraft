//! Chat, Tab list, BossBar, scoreboard, titles, advancements & command tree packet decoders.

use crate::chunk::{read_f32_be, read_i32_be, read_i64_be};
use crate::conn::VanillaClientConn;
use crate::nbt::read_uuid;
use crate::text_component::decode_network_text_component;
use crate::{
    BossBarAction, ChatTrustKind, PlayerListDelta, ProtoError, WorldEvent, read_string, read_varint,
};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
impl VanillaClientConn {
    pub fn parse_disguised_chat_component(
        body: &[u8],
    ) -> Result<(crate::text_component::TextComponent, String), ProtoError> {
        if body.is_empty() {
            return Err(ProtoError::UnexpectedEof);
        }
        let mut c = 0;
        Ok(decode_network_text_component(body, &mut c))
    }

    /// Safely decode Java `DisguisedChat` text component without failing on fallback payloads.
    pub fn parse_disguised_chat(body: &[u8]) -> Result<String, ProtoError> {
        Ok(Self::parse_disguised_chat_component(body)?.1)
    }

    /// N17 (v186): Decode Java `Explode` packet (`center` + optional `player_knockback` for wind-charge jumps & TNT).
    /// F27 (v107): Decode Java Play S2C `CommandSuggestions` (`0x10`), properly skipping Network NBT tooltips
    /// so subsequent candidate entries stay byte-aligned on 1.21.4 (769) & 26.4.1 (779).
    pub fn parse_command_suggestions_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let id = read_varint(body, &mut c)?;
        let start = read_varint(body, &mut c)?;
        let length = read_varint(body, &mut c)?;
        let count = read_varint(body, &mut c)?.clamp(0, 128) as usize;
        let mut matches = Vec::with_capacity(count);
        for _ in 0..count {
            let Ok(entry) = read_string(body, &mut c, 32767) else {
                break;
            };
            matches.push(entry);
            if c < body.len() {
                let has_tooltip = body[c] != 0;
                c += 1;
                if has_tooltip {
                    let _ = decode_network_text_component(body, &mut c);
                }
            }
        }
        Ok(WorldEvent::CommandSuggestions {
            id,
            start,
            length,
            matches,
        })
    }

    pub fn parse_commands_tree_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        Self::parse_commands_tree_packet_for_protocol(body, 779)
    }

    pub fn parse_commands_tree_packet_for_protocol(
        body: &[u8],
        protocol_version: i32,
    ) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let count = read_varint(body, &mut c)?.clamp(0, 8192) as usize;
        let mut nodes_children: Vec<Vec<usize>> = Vec::with_capacity(count);
        let mut node_literal: Vec<Option<String>> = Vec::with_capacity(count);
        let mut parse_ok = true;

        for _ in 0..count {
            if c >= body.len() {
                parse_ok = false;
                break;
            }
            let flags = body[c];
            c += 1;
            let node_type = flags & 0x03;
            let has_redirect = (flags & 0x08) != 0;
            let has_suggestions = (flags & 0x10) != 0;

            let child_count = match read_varint(body, &mut c) {
                Ok(n) if (0..=4096).contains(&n) => n as usize,
                _ => {
                    parse_ok = false;
                    break;
                }
            };
            let mut children = Vec::with_capacity(child_count);
            for _ in 0..child_count {
                if let Ok(ch) = read_varint(body, &mut c) {
                    if ch >= 0 {
                        children.push(ch as usize);
                    }
                } else {
                    parse_ok = false;
                    break;
                }
            }
            if !parse_ok {
                break;
            }
            if has_redirect && read_varint(body, &mut c).is_err() {
                parse_ok = false;
                break;
            }
            let mut lit = None;
            if node_type == 1 {
                // Literal node: single UTF-8 command/subcommand name
                if let Ok(name) = read_string(body, &mut c, 256) {
                    lit = Some(name);
                } else {
                    parse_ok = false;
                    break;
                }
            } else if node_type == 2 {
                // Argument node: name (String), parser_id (VarInt), parser-specific properties...
                if read_string(body, &mut c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
                let Ok(parser_id) = read_varint(body, &mut c) else {
                    parse_ok = false;
                    break;
                };
                // Skip known fixed-size Brigadier argument parser properties; stop gracefully on complex parsers
                let skip_ok = match parser_id {
                    0 => true, // brigadier:bool
                    1 | 2 => {
                        // brigadier:float / double: flags byte + optional min/max
                        if c < body.len() {
                            let pf = body[c];
                            c += 1;
                            let sz = if parser_id == 1 { 4 } else { 8 };
                            let need = (if (pf & 1) != 0 { sz } else { 0 })
                                + (if (pf & 2) != 0 { sz } else { 0 });
                            if c + need <= body.len() {
                                c += need;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                    3 | 4 => {
                        // brigadier:integer / long
                        if c < body.len() {
                            let pf = body[c];
                            c += 1;
                            let sz = if parser_id == 3 { 4 } else { 8 };
                            let need = (if (pf & 1) != 0 { sz } else { 0 })
                                + (if (pf & 2) != 0 { sz } else { 0 });
                            if c + need <= body.len() {
                                c += need;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                    5 => read_varint(body, &mut c).is_ok(), // brigadier:string (behavior VarInt)
                    6 if c < body.len() => {
                        c += 1;
                        true
                    } // minecraft:entity (flags u8)
                    7..=16 => true, // game_profile..color (no properties)
                    id if protocol_version >= 770 => match id {
                        17..=30 | 32..=42 | 48..=54 => true,
                        31 if c < body.len() => {
                            c += 1;
                            true
                        } // minecraft:score_holder (flags u8)
                        43 if c + 4 <= body.len() => {
                            c += 4;
                            true
                        } // minecraft:time (min i32)
                        44..=47 => read_string(body, &mut c, 256).is_ok(), // resource_or_tag / resource_key
                        _ => false,
                    },
                    id => match id {
                        17..=29 | 31..=41 | 47..=52 => true,
                        30 if c < body.len() => {
                            c += 1;
                            true
                        } // minecraft:score_holder (flags u8)
                        42 if c + 4 <= body.len() => {
                            c += 4;
                            true
                        } // minecraft:time (min i32)
                        43..=46 => read_string(body, &mut c, 256).is_ok(), // resource_or_tag / resource_key
                        _ => false,
                    },
                };
                if !skip_ok {
                    parse_ok = false;
                    break;
                }
                if has_suggestions && read_string(body, &mut c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            nodes_children.push(children);
            node_literal.push(lit);
        }

        let mut root_commands = Vec::new();
        if parse_ok {
            if let Ok(root_idx) = read_varint(body, &mut c) {
                let r = root_idx.max(0) as usize;
                if let Some(children) = nodes_children.get(r) {
                    for &ch in children {
                        if let Some(Some(name)) = node_literal.get(ch) {
                            if !name.is_empty() && !root_commands.contains(name) {
                                root_commands.push(name.clone());
                            }
                        }
                    }
                }
            }
        }
        // Fallback: if root is node 0 (standard Mojang layout) and later argument nodes used an unknown parser,
        // still extract root node 0's direct literal children that were decoded before stopping.
        if root_commands.is_empty() {
            if let Some(children) = nodes_children.first() {
                for &ch in children {
                    if let Some(Some(name)) = node_literal.get(ch) {
                        if !name.is_empty() && !root_commands.contains(name) {
                            root_commands.push(name.clone());
                        }
                    }
                }
            }
        }
        root_commands.sort();
        Ok(WorldEvent::CommandsTree { root_commands })
    }

    /// Official Mojang Java `26.4.1` (protocol 779) clientbound Play packet decoder.
    pub(super) fn parse_chat_ui_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x10 => Ok(Some(Self::parse_command_suggestions_packet(body)?)), // command_suggestions
            0x11 => Ok(Some(Self::parse_commands_tree_packet_for_protocol(body, 779)?)), // commands (Brigadier tree)
            0x0A => Self::parse_chat_ui_event(0x0A, body),                // boss_event
            0x22 => Self::parse_chat_ui_event(0x1F, body),                // disguised_chat (26.4.1)
            0x43 => Self::parse_player_chat_packet(body, 779),            // player_chat (26.4.1: prepends global_index VarInt)
            0x47 => Self::parse_chat_ui_event(0x3F, body),                // player_info_remove (26.4.1)
            0x48 => Self::parse_chat_ui_event(0x40, body),                // player_info_update (26.4.1)
            0x51 => Self::parse_chat_ui_event(0x49, body),                // reset_score (26.4.1)
            0x5A => Self::parse_chat_ui_event(0x50, body),                // set_action_bar_text (26.4.1)
            0x65 => Self::parse_chat_ui_event(0x5D, body),                // set_display_objective (26.4.1)
            0x6D => Self::parse_chat_ui_event(0x64, body),                // set_objective (26.4.1)
            0x71 => Self::parse_chat_ui_event(0x68, body),                // set_score (26.4.1)
            0x73 => Self::parse_chat_ui_event(0x69, body),                // set_subtitle_text (26.4.1)
            0x75 => Self::parse_chat_ui_event(0x6B, body),                // set_title_text (26.4.1)
            0x76 => Self::parse_chat_ui_event(0x6C, body),                // set_titles_animation (26.4.1)
            0x7D => {
                // system_chat: NBT text component + overlay bool
                let (comp, msg) = decode_network_text_component(body, &mut c);
                let overlay = c < body.len() && body[c] != 0;
                if overlay {
                    Ok(Some(WorldEvent::ActionBarText {
                        text: msg,
                        component: Some(comp),
                    }))
                } else {
                    Ok(Some(WorldEvent::Chat {
                        message: msg,
                        component: Some(comp),
                        trust: ChatTrustKind::System,
                        sender_uuid: None,
                        signature: None,
                    }))
                }
            }
            0x7E => Self::parse_chat_ui_event(0x73, body),                // tab_list (26.4.1)
            0x86 => Self::parse_chat_ui_event(0x7B, body),                // update_advancements (26.4.1)
            0x53 => {
                // resource_pack_push (26.4.1 official)
                Self::parse_system_event(0x4A, body)
            }
            _ => Ok(None),
        }
    }

    /// Protocol-aware `ClientboundPlayerChatPacket` decoder (`0x3B` on 769, `0x43` on 779).
    /// On Java 1.21.5+ / 26.4.1 (`>= 779`), a `global_index: VarInt` precedes `sender_uuid`.
    fn parse_player_chat_packet(
        body: &[u8],
        protocol_version: i32,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if body.len() <= 20 {
            return Ok(None);
        }
        let mut c = 0usize;
        if protocol_version >= 779 {
            let _global_index = read_varint(body, &mut c)?;
        }
        let sender_uuid = read_uuid(body, &mut c).ok();
        let _sender_index = read_varint(body, &mut c);
        let mut signature: Option<[u8; 256]> = None;
        if c < body.len() {
            let has_sig = body[c] != 0;
            c += 1;
            if has_sig {
                if c + 256 > body.len() {
                    return Ok(None);
                }
                let mut sig = [0u8; 256];
                sig.copy_from_slice(&body[c..c + 256]);
                signature = Some(sig);
                c += 256;
            }
        }
        if let Ok(msg) = read_string(body, &mut c, 512) {
            if !msg.is_empty() {
                let comp = crate::text_component::parse_legacy_or_json_component(&msg);
                let trust = if signature.is_some() {
                    ChatTrustKind::Signed
                } else {
                    ChatTrustKind::Unsigned
                };
                return Ok(Some(WorldEvent::Chat {
                    message: crate::text_component::strip_legacy_codes(&msg),
                    component: Some(comp),
                    trust,
                    sender_uuid,
                    signature,
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn parse_chat_ui_event(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x11 => Ok(Some(Self::parse_commands_tree_packet_for_protocol(body, 769)?)),
            0x0A => {
                // BossEvent (1.21.4): uuid (16B), action (VarInt)
                let uuid = read_uuid(body, &mut c)?;
                let action_id = read_varint(body, &mut c)?;
                let action = match action_id {
                    0 => {
                        let (title_comp, title) = decode_network_text_component(body, &mut c);
                        let health = read_f32_be(body, &mut c)?;
                        let color = read_varint(body, &mut c)? as u8;
                        let division = read_varint(body, &mut c)? as u8;
                        BossBarAction::Add {
                            title,
                            title_component: Some(title_comp),
                            health,
                            color,
                            division,
                        }
                    }
                    1 => BossBarAction::Remove,
                    2 => {
                        let health = read_f32_be(body, &mut c)?;
                        BossBarAction::UpdateHealth { health }
                    }
                    3 => {
                        let (title_comp, title) = decode_network_text_component(body, &mut c);
                        BossBarAction::UpdateTitle {
                            title,
                            title_component: Some(title_comp),
                        }
                    }
                    4 => {
                        let color = read_varint(body, &mut c)? as u8;
                        let division = read_varint(body, &mut c)? as u8;
                        BossBarAction::UpdateStyle { color, division }
                    }
                    5 => {
                        let flags = body.get(c).copied().ok_or(ProtoError::UnexpectedEof)?;
                        BossBarAction::UpdateFlags { flags }
                    }
                    _ => return Ok(None),
                };
                Ok(Some(WorldEvent::BossBar { uuid, action }))
            }
            0x73 => {
                // TabList (Java Play S2C): header (Network NBT), footer (Network NBT)
                let (h_comp, header) = decode_network_text_component(body, &mut c);
                let (f_comp, footer) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::TabListHeaderFooter {
                    header,
                    footer,
                    header_component: Some(h_comp),
                    footer_component: Some(f_comp),
                }))
            }
            0x3B => Self::parse_player_chat_packet(body, 769),
            0x6F => {
                // N32 (v201): SoundEntity: Holder<SoundEvent>, category(0..=9), entity_id, volume, pitch, seed
                let mut c = 0usize;
                let id_plus_one = read_varint(body, &mut c)?;
                let (sound_id, sound_name, fixed_range) = if id_plus_one == 0 {
                    let name = read_string(body, &mut c, 256).ok();
                    let range = if c < body.len() && body[c] != 0 {
                        c += 1;
                        read_f32_be(body, &mut c).ok()
                    } else {
                        if c < body.len() {
                            c += 1;
                        }
                        None
                    };
                    (-1, name, range)
                } else {
                    (id_plus_one - 1, None, None)
                };
                let category = read_varint(body, &mut c).unwrap_or(0).clamp(0, 9);
                let entity_id = read_varint(body, &mut c).unwrap_or(0);
                let volume = read_f32_be(body, &mut c).unwrap_or(1.0);
                let pitch = read_f32_be(body, &mut c).unwrap_or(1.0);
                let seed = read_i64_be(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::SoundEntity {
                    sound_id,
                    sound_name,
                    fixed_range,
                    category,
                    entity_id,
                    volume,
                    pitch,
                    seed,
                }))
            }
            0x7B => {
                // R58 (v58): UpdateAdvancements (Java Play S2C): reset (bool), mapping_count (VarInt), ...
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let reset = body[c] != 0;
                c += 1;
                let count = read_varint(body, &mut c).unwrap_or(0).clamp(0, 256) as usize;
                let mut added = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    let Ok(id) = read_string(body, &mut c, 256) else {
                        break;
                    };
                    let nice = id
                        .rsplit('/')
                        .next()
                        .unwrap_or(&id)
                        .replace('_', " ")
                        .to_ascii_uppercase();
                    added.push((id, nice));
                    // Remaining advancement display/criteria payload varies by version; stop if trailing bytes are structured.
                    if c >= body.len() {
                        break;
                    }
                }
                if reset || !added.is_empty() {
                    return Ok(Some(WorldEvent::AdvancementsSync {
                        reset,
                        added,
                        removed: Vec::new(),
                    }));
                }
                Ok(None)
            }
            0x10 => Ok(Some(Self::parse_command_suggestions_packet(body)?)),
            0x1F => {
                // DisguisedChat (1.21.4): message (Network NBT TextComponent)
                let (comp, message) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::Chat {
                    message,
                    component: Some(comp),
                    trust: ChatTrustKind::Unsigned,
                    sender_uuid: None,
                    signature: None,
                }))
            }
            0x3F => {
                // PlayerInfoRemove (1.21.4): count (VarInt) + uuid[]
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut uuids = Vec::with_capacity(count.min(256));
                for _ in 0..count.min(256) {
                    uuids.push(read_uuid(body, &mut c)?);
                }
                Ok(Some(WorldEvent::PlayerInfoRemove { uuids }))
            }
            0x40 => {
                // PlayerInfoUpdate (1.21.4): actions bitmask (u8) + count (VarInt) + entries
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let actions = body[c];
                c += 1;
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut entries = Vec::with_capacity(count.min(256));
                for _ in 0..count.min(256) {
                    let uuid = read_uuid(body, &mut c)?;
                    let mut delta = PlayerListDelta {
                        uuid,
                        name: None,
                        display_name: None,
                        gamemode: None,
                        ping_ms: None,
                        listed: None,
                        skin_url: None,
                        skin_is_slim: false,
                        cape_url: None,
                    };
                    if (actions & 0x01) != 0 {
                        // AddPlayer: name + properties[]
                        let name = read_string(body, &mut c, 64)?;
                        delta.name = Some(name);
                        let prop_count = read_varint(body, &mut c)?.max(0) as usize;
                        for _ in 0..prop_count.min(32) {
                            let pname = read_string(body, &mut c, 32767)?;
                            let pval = read_string(body, &mut c, 32767)?;
                            if pname == "textures" {
                                if let Some(tex) =
                                    crate::mojang_auth::extract_textures_from_b64(&pval)
                                {
                                    delta.skin_url = tex.skin_url;
                                    delta.skin_is_slim = tex.is_slim;
                                    delta.cape_url = tex.cape_url;
                                }
                            }
                            if c >= body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let is_signed = body[c] != 0;
                            c += 1;
                            if is_signed {
                                let _sig = read_string(body, &mut c, 32767)?;
                            }
                        }
                    }
                    if (actions & 0x02) != 0 {
                        // InitializeChat: has_sig (bool), [session_id (16B), expires_at (i64),
                        // public_key (VarInt len + bytes), signature (VarInt len + bytes)]
                        if c >= body.len() {
                            return Err(ProtoError::UnexpectedEof);
                        }
                        let has_sig = body[c] != 0;
                        c += 1;
                        if has_sig {
                            if c + 24 > body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            c += 16; // session_id UUID
                            c += 8; // expires_at i64
                            let pk_len = read_varint(body, &mut c)?.max(0) as usize;
                            if c.checked_add(pk_len).is_none_or(|e| e > body.len()) {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            c += pk_len;
                            let sig_len = read_varint(body, &mut c)?.max(0) as usize;
                            if c.checked_add(sig_len).is_none_or(|e| e > body.len()) {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            c += sig_len;
                        }
                    }
                    if (actions & 0x04) != 0 {
                        delta.gamemode = Some(read_varint(body, &mut c)?);
                    }
                    if (actions & 0x08) != 0 {
                        if c >= body.len() {
                            return Err(ProtoError::UnexpectedEof);
                        }
                        delta.listed = Some(body[c] != 0);
                        c += 1;
                    }
                    if (actions & 0x10) != 0 {
                        delta.ping_ms = Some(read_varint(body, &mut c)?);
                    }
                    if (actions & 0x20) != 0 && c < body.len() {
                        let has_display = body[c] != 0;
                        c += 1;
                        if has_display {
                            let (disp_comp, _) = decode_network_text_component(body, &mut c);
                            delta.display_name = Some(disp_comp);
                        }
                    }
                    entries.push(delta);
                }
                Ok(Some(WorldEvent::PlayerInfoUpdate { entries }))
            }
            0x49 => {
                // ResetScore (1.21.4+): owner (String), has_objective (bool), [objective (String)]
                let owner = read_string(body, &mut c, 32767)?;
                let objective = if c < body.len() {
                    let has_obj = body[c] != 0;
                    c += 1;
                    if has_obj {
                        Some(read_string(body, &mut c, 256)?)
                    } else {
                        None
                    }
                } else {
                    None
                };
                Ok(Some(WorldEvent::ScoreboardReset { owner, objective }))
            }
            0x5D => {
                // SetDisplayObjective: position (VarInt: 0=List, 1=Sidebar, 2=BelowName), name (String)
                let position = read_varint(body, &mut c)?;
                let name = read_string(body, &mut c, 256)?;
                Ok(Some(WorldEvent::ScoreboardDisplay { position, name }))
            }
            0x64 => {
                // SetObjective (1.21.4): name (String), mode (u8: 0=Create, 1=Remove, 2=Update), [display_name]
                let name = read_string(body, &mut c, 256)?;
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let mode = body[c];
                c += 1;
                let (display_component, display_name) = if mode != 1 {
                    let (comp, plain) = decode_network_text_component(body, &mut c);
                    (Some(comp), plain)
                } else {
                    (None, String::new())
                };
                Ok(Some(WorldEvent::ScoreboardObjective {
                    name,
                    mode,
                    display_name,
                    display_component,
                }))
            }
            0x68 => {
                // SetScore (1.21.4): owner (String), objective (String), score (VarInt), has_display (bool), [display]
                let owner = read_string(body, &mut c, 32767)?;
                let objective = read_string(body, &mut c, 256)?;
                let score = read_varint(body, &mut c)?;
                let (display_name, display_component) = if c < body.len() && body[c] != 0 {
                    c += 1;
                    let (comp, plain) = decode_network_text_component(body, &mut c);
                    (Some(plain), Some(comp))
                } else {
                    (None, None)
                };
                Ok(Some(WorldEvent::ScoreboardScore {
                    owner,
                    objective,
                    score,
                    display_name,
                    display_component,
                }))
            }
            0x50 => {
                // SetActionBarText (1.21.4)
                let (comp, text) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::ActionBarText {
                    text,
                    component: Some(comp),
                }))
            }
            0x69 => {
                // SetSubtitleText (1.21.4)
                let (comp, text) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::SubtitleText {
                    text,
                    component: Some(comp),
                }))
            }
            0x6B => {
                // SetTitleText (1.21.4)
                let (comp, text) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::TitleText {
                    text,
                    component: Some(comp),
                }))
            }
            0x6C => {
                // SetTitlesAnimation (1.21.4): fade_in, stay, fade_out (i32 ticks)
                let fade_in = read_i32_be(body, &mut c)?;
                let stay = read_i32_be(body, &mut c)?;
                let fade_out = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::TitlesAnimation {
                    fade_in,
                    stay,
                    fade_out,
                }))
            }
            0x72 => {
                // SystemChat (1.21.4): Network NBT text component + overlay (bool)
                let (comp, message) = decode_network_text_component(body, &mut c);
                let overlay = c < body.len() && body[c] != 0;
                if overlay {
                    Ok(Some(WorldEvent::ActionBarText {
                        text: message,
                        component: Some(comp),
                    }))
                } else {
                    Ok(Some(WorldEvent::Chat {
                        message,
                        component: Some(comp),
                        trust: ChatTrustKind::System,
                        sender_uuid: None,
                        signature: None,
                    }))
                }
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod command_suggestions_decode_tests {
    use super::VanillaClientConn;
    use crate::{WorldEvent, write_string, write_varint};

    #[test]
    fn parse_command_suggestions_preserves_alignment_across_nbt_tooltips() {
        let mut body = Vec::new();
        write_varint(&mut body, 42); // id
        write_varint(&mut body, 4); // start
        write_varint(&mut body, 2); // length
        write_varint(&mut body, 2); // count
        // Entry 1 with Network NBT String tooltip (tag 0x08 + u16 len + bytes)
        write_string(&mut body, "Alice");
        body.push(1); // has_tooltip = true
        body.push(0x08); // TAG_String
        body.extend_from_slice(&(6u16).to_be_bytes());
        body.extend_from_slice(b"Player");
        // Entry 2 without tooltip
        write_string(&mut body, "Alex");
        body.push(0);

        let ev = VanillaClientConn::parse_command_suggestions_packet(&body).unwrap();
        match ev {
            WorldEvent::CommandSuggestions {
                id,
                start,
                length,
                matches,
            } => {
                assert_eq!(id, 42);
                assert_eq!(start, 4);
                assert_eq!(length, 2);
                assert_eq!(matches, vec!["Alice".to_owned(), "Alex".to_owned()]);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}

#[cfg(test)]
mod chat_sender_uuid_tests {
    use super::*;
    use crate::{write_string, write_varint};

    #[test]
    fn player_chat_0x3b_preserves_authoritative_sender_uuid() {
        let uuid: [u8; 16] = [
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
            0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
        ];
        let mut body = Vec::new();
        body.extend_from_slice(&uuid);
        write_varint(&mut body, 0); // index
        body.push(0); // has_sig = false
        write_string(&mut body, "hello authoritative uuid");
        body.extend_from_slice(&[0u8; 16]);

        let ev = VanillaClientConn::parse_chat_ui_event(0x3B, &body)
            .expect("decode ok")
            .expect("should emit Chat");
        match ev {
            WorldEvent::Chat {
                message,
                trust,
                sender_uuid,
                ..
            } => {
                assert_eq!(message, "hello authoritative uuid");
                assert_eq!(trust, ChatTrustKind::Unsigned);
                assert_eq!(sender_uuid, Some(uuid));
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
