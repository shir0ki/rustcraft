//! Java Edition Play-phase client-to-server (C2S) packet encoders & senders.

use crate::ProtoError;
use crate::conn::{ConnState, VanillaClientConn, pack_block_pos};
use crate::{write_string, write_varint};

impl VanillaClientConn {
    /// Send `ChunkBatchReceived` (`0x09` in Play) so the vanilla server keeps streaming chunks.
    pub async fn send_chunk_batch_received(&mut self, chunks_per_tick: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(5);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0B } else { 0x09 });
        pkt.extend_from_slice(&chunks_per_tick.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send a plain chat message (`0x07` in Play).
    pub async fn send_chat_message(&mut self, msg: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(msg.len() + 32);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x09 } else { 0x07 });
        write_string(&mut pkt, msg);
        // timestamp + salt + has_signature=false + message_count=0 + ack_bitset(3 bytes)
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        pkt.extend_from_slice(&[0u8; 3]);
        self.send_raw(&pkt).await
    }

    /// Send a slash command without leading `/` (`0x05` in Play).
    pub async fn send_chat_command(&mut self, cmd: &str) -> Result<(), ProtoError> {
        let clean = cmd.strip_prefix('/').unwrap_or(cmd);
        let mut pkt = Vec::with_capacity(clean.len() + 8);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x07 } else { 0x05 });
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
        let mut pkt = Vec::with_capacity(40);
        write_varint(&mut pkt, 0x00);
        write_varint(&mut pkt, teleport_id);
        if self.protocol_version >= 779 {
            pkt.extend_from_slice(&x.to_be_bytes());
            pkt.extend_from_slice(&y.to_be_bytes());
            pkt.extend_from_slice(&z.to_be_bytes());
            pkt.extend_from_slice(&yaw.to_be_bytes());
            pkt.extend_from_slice(&pitch.to_be_bytes());
        }
        self.send_raw(&pkt).await
    }

    /// Send `ConfirmTeleportation` (`0x00` in Play) with zeroed position fallback.
    pub async fn send_confirm_teleport(&mut self, teleport_id: i32) -> Result<(), ProtoError> {
        self.send_confirm_teleport_pos(teleport_id, 0.0, 0.0, 0.0, 0.0, 0.0).await
    }

    /// Send Play `KeepAlive` acknowledgment (`0x1A`).
    pub async fn send_keep_alive(&mut self, id: i64) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(9);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1C } else { 0x1A });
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
        let mut pkt = Vec::with_capacity(34);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1F } else { 0x1D });
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        // Flags bit 0 = on_ground
        pkt.push(if on_ground { 0x01 } else { 0x00 });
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
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x25 });
        write_varint(&mut pkt, wire_status);
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(face);
        write_varint(&mut pkt, sequence);
        self.send_raw(&pkt).await
    }

    /// Send `ClientCommand` (`0x0A` in Play): `0` = Perform Respawn, `1` = Request Stats.
    pub async fn send_client_command(&mut self, action_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0C } else { 0x0A });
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
            write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1A } else { 0x16 });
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
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x2A } else { 0x26 });
        write_varint(&mut pkt, entity_id);
        write_varint(&mut pkt, action_id);
        write_varint(&mut pkt, 0); // jump boost
        self.send_raw(&pkt).await
    }

    /// Send `SetCarriedItem` (`0x2F` in Play): sync active hotbar slot `0..=8`.
    pub async fn send_set_carried_item(&mut self, slot: u16) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x36 } else { 0x2F });
        pkt.extend_from_slice(&(slot.min(8) as i16).to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send `PlayerLoaded` (`0x2C` in Play on `26.4.1+`).
    pub async fn send_player_loaded(&mut self) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            self.send_raw(&[0x2C]).await?;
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

    /// Send Java `PlayerAction` status=5 (`ReleaseUseItem`) for bow release, eating stop, shield lower.
    pub async fn send_release_use_item(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x28 });
        write_varint(&mut pkt, if self.protocol_version >= 779 { 6 } else { 5 });
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        self.send_raw(&pkt).await
    }

    pub async fn send_swing(&mut self, main_hand: bool) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            return Ok(()); // 26.4.1 folds arm swing into attack/use_item; 0x36 is set_carried_item!
        }
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, 0x36);
        write_varint(&mut pkt, if main_hand { 0 } else { 1 });
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` status=6 (`SwapItemWithOffhand`, `F` key) (`0x25` in Play).
    pub async fn send_swap_offhand(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x25 });
        write_varint(&mut pkt, if self.protocol_version >= 779 { 8 } else { 6 }); // SwapItemWithOffhand
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0); // face
        write_varint(&mut pkt, 0); // sequence
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClick` (`0x0F` in Play) for server chests & custom plugin GUIs.
    pub async fn send_container_click(
        &mut self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(20);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x12 } else { 0x0F });
        write_varint(&mut pkt, window_id);
        write_varint(&mut pkt, state_id);
        pkt.extend_from_slice(&slot.to_be_bytes());
        pkt.push(button as u8);
        write_varint(&mut pkt, mode);
        write_varint(&mut pkt, 0); // changed_slots = 0
        write_varint(&mut pkt, 0); // carried_item count = 0 (empty)
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClose` (`0x10` in Play).
    pub async fn send_container_close(&mut self, window_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(6);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x13 } else { 0x10 });
        write_varint(&mut pkt, window_id);
        self.send_raw(&pkt).await
    }

    /// Send Java `CommandSuggestionRequest` (`0x0B` in Play) for Tab completion.
    pub async fn send_command_suggestion_request(&mut self, id: i32, text: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12 + text.len());
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0F } else { 0x0B });
        write_varint(&mut pkt, id);
        write_string(&mut pkt, text);
        self.send_raw(&pkt).await
    }

    /// Send Java `CookieResponse` (`0x01` in Configuration, `0x13` on 769 / `0x15` on 779 Play).
    pub async fn send_cookie_response(&mut self, key: &str, payload: Option<&[u8]>) -> Result<(), ProtoError> {
        let pid = match self.state {
            ConnState::Configuration => 0x01,
            _ => if self.protocol_version >= 779 { 0x15 } else { 0x13 },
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
        self.send_raw(&resp).await
    }

    /// Send Java `CustomPayload` (`0x02` in Configuration, `0x14` on 769 / `0x16` on 779 Play).
    pub async fn send_custom_payload(&mut self, channel: &str, data: &[u8]) -> Result<(), ProtoError> {
        let pid = match self.state {
            ConnState::Configuration => 0x02,
            _ => if self.protocol_version >= 779 { 0x16 } else { 0x14 },
        };
        let mut pkt = Vec::with_capacity(channel.len() + data.len() + 8);
        write_varint(&mut pkt, pid);
        write_string(&mut pkt, channel);
        pkt.extend_from_slice(data);
        self.send_raw(&pkt).await
    }

    /// Send Java `minecraft:brand` plugin message identifying this client (at most once per connection,
    /// since Mojang 26.4.1 rejects duplicate brand packets with `Brand already set`).
    pub async fn send_client_brand(&mut self, brand: &str) -> Result<(), ProtoError> {
        if self.brand_sent {
            return Ok(());
        }
        self.brand_sent = true;
        let mut payload = Vec::with_capacity(brand.len() + 5);
        write_string(&mut payload, brand);
        self.send_custom_payload("minecraft:brand", &payload).await
    }

    /// Send Java `ResourcePackResponse` (`0x2D` in Play): 0=Loaded, 1=Declined, 2=Failed, 3=Accepted.
    pub async fn send_resource_pack_response(&mut self, uuid: [u8; 16], result: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(20);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x32 } else { 0x2D });
        pkt.extend_from_slice(&uuid);
        write_varint(&mut pkt, result);
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAbilities` (`0x27` in Play): flags bit 0x02 = is_flying.
    pub async fn send_player_abilities(&mut self, flying: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x28 } else { 0x27 });
        pkt.push(if flying { 0x02 } else { 0x00 });
        self.send_raw(&pkt).await
    }

    /// Send Java `UseItem` (`0x3D` in Play) for eating, bow draw, shield raise, ender pearl.
    pub async fn send_use_item(&mut self, hand: i32, seq: i32, yaw: f32, pitch: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(16);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x43 } else { 0x3D });
        write_varint(&mut pkt, hand);
        write_varint(&mut pkt, seq);
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` (`0x28` in Play) drop item: status 3 = whole stack (`Ctrl+Q`), 4 = single (`Q`).
    pub async fn send_drop_item(&mut self, entire_stack: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(16);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x28 });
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

    /// Send Java `SignUpdate` (`0x35` in Play) with 4 edited sign lines.
    pub async fn send_sign_update(&mut self, x: i32, y: i32, z: i32, is_front: bool, lines: [&str; 4]) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(64);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x3E } else { 0x35 });
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(if is_front { 1 } else { 0 });
        for line in lines {
            write_string(&mut pkt, line);
        }
        self.send_raw(&pkt).await
    }

    /// Send Java `RenameItem` (`0x29` in Play) for Anvil item renaming.
    pub async fn send_rename_item(&mut self, name: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(8 + name.len());
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x31 } else { 0x29 });
        write_string(&mut pkt, name);
        self.send_raw(&pkt).await
    }

    /// Send Java `MoveVehicle` (`0x1E` in Play) when riding a boat/minecart/mount.
    pub async fn send_move_vehicle(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(36);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x22 } else { 0x1E });
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send Java `PaddleBoat` (`0x25` in Play).
    pub async fn send_paddle_boat(&mut self, left: bool, right: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x23 } else { 0x25 });
        pkt.push(u8::from(left));
        pkt.push(u8::from(right));
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerInput` (`0x26` in Play): bitflags (0x01=fwd, 0x02=back, 0x04=left, 0x08=right, 0x10=jump, 0x20=sneak, 0x40=sprint).
    pub async fn send_player_input(&mut self, flags: u8) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x2B } else { 0x26 });
        pkt.push(flags);
        self.send_raw(&pkt).await
    }

    /// Send Java `PickItemFromBlock` (`0x20` in Play) on middle-click.
    pub async fn send_pick_item_from_block(&mut self, x: i32, y: i32, z: i32, include_data: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x24 } else { 0x20 });
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(u8::from(include_data));
        self.send_raw(&pkt).await
    }

    /// Send Java `PlaceRecipe` (`0x24` in Play) from our Bedrock-style Recipe Book.
    /// Send `EnchantItem (0x0E)` when clicking one of the 3 enchanting table tiers (button 0..=2).
    pub async fn send_enchant_item(&mut self, window_id: i32, button_id: u8) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(8);
        write_varint(&mut p, if self.protocol_version >= 779 { 0x11 } else { 0x0E });
        write_varint(&mut p, window_id);
        p.push(button_id);
        self.send_raw(&p).await
    }

    /// Send `SelectTrade (0x2E)` when picking a villager trade offer index.
    pub async fn send_select_trade(&mut self, slot: i32) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(8);
        write_varint(&mut p, if self.protocol_version >= 779 { 0x34 } else { 0x2E });
        write_varint(&mut p, slot);
        self.send_raw(&p).await
    }

    pub async fn send_place_recipe(&mut self, window_id: i32, recipe_id: i32, make_all: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x27 } else { 0x24 });
        write_varint(&mut pkt, window_id);
        write_varint(&mut pkt, recipe_id);
        pkt.push(u8::from(make_all));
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
        let mut pkt = Vec::with_capacity(28);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x42 } else { 0x38 });
        write_varint(&mut pkt, 0); // main hand
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        write_varint(&mut pkt, face);
        // Cursor hit offset inside face (center)
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.push(0); // inside_block = false
        pkt.push(0); // world_border_hit = false
        write_varint(&mut pkt, sequence);
        self.send_raw(&pkt).await
    }

}
