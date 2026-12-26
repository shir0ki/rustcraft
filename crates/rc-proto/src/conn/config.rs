//! Login encryption/compression negotiation and Configuration state packet handlers.

use std::time::Duration;

use crate::chunk::{read_i32_be, read_i64_be};
use crate::crypto::{
    Aes128Cfb8, generate_shared_secret, mojang_server_hash, rsa_pkcs1_v15_encrypt,
};
use crate::nbt::read_uuid;
use crate::text_component::decode_text_component_lossy;
use crate::{ProtoError, WorldEvent, read_string, read_varint, write_varint};

use super::handshake::extract_login_disconnect_text;
use super::{ConnState, VanillaClientConn};

impl VanillaClientConn {
    pub fn set_initial_cookies(&mut self, cookies: std::collections::HashMap<String, Vec<u8>>) {
        for (k, v) in cookies {
            self.registry.store_cookie(k, v);
        }
    }
    pub fn store_cookie(&mut self, key: String, payload: Vec<u8>) {
        self.registry.store_cookie(key, payload);
    }

    pub fn take_config_resource_packs(&mut self) -> Vec<WorldEvent> {
        std::mem::take(&mut self.config_resource_packs)
    }

    /// Decode Java `CookieRequest` (`0x00` Config / `0x16` Play).
    pub fn parse_cookie_request_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let key = read_string(body, &mut c, 32767)?;
        Ok(WorldEvent::CookieRequest { key })
    }

    /// Decode Java `StoreCookie` (`0x0A` Config / `0x76` Play); enforces Vanilla 5 KiB cookie limit.
    pub fn parse_store_cookie_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let key = read_string(body, &mut c, 32767)?;
        let len = read_varint(body, &mut c)?;
        if !(0..=5120).contains(&len) {
            return Err(ProtoError::Io(format!("invalid StoreCookie length: {len}")));
        }
        let end = c
            .checked_add(len as usize)
            .ok_or(ProtoError::UnexpectedEof)?;
        if end > body.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let payload = body[c..end].to_vec();
        Ok(WorldEvent::StoreCookie { key, payload })
    }

    /// Decode Java `CustomPayload` (`0x01` Config / `0x19` Play) into `WorldEvent::CustomPayload`.
    pub fn parse_custom_payload_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let channel = read_string(body, &mut c, 32767)?;
        let max_len = 1_048_576usize;
        let remaining = body.len().saturating_sub(c);
        if remaining > max_len {
            return Err(ProtoError::Io(format!(
                "CustomPayload too large: {remaining}"
            )));
        }
        let data = body[c..].to_vec();
        Ok(WorldEvent::CustomPayload { channel, data })
    }

    /// Decode Java 1.21.2+/26.4.1 `UpdateRecipes` summary counts (`property_set_count`, `stonecutter_count`).
    pub fn parse_update_recipes_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let property_set_count = read_varint(body, &mut c)?.max(0) as usize;
        // Skip property set entries safely; fall back to 0 stonecutter recipes if variable entries terminate early.
        let mut stonecutter_count = 0usize;
        for _ in 0..property_set_count.min(256) {
            if read_string(body, &mut c, 256).is_err() {
                return Ok(WorldEvent::UpdateRecipes {
                    property_set_count,
                    stonecutter_count: 0,
                });
            }
            let Ok(item_count) = read_varint(body, &mut c) else {
                return Ok(WorldEvent::UpdateRecipes {
                    property_set_count,
                    stonecutter_count: 0,
                });
            };
            if !(0..=65_536).contains(&item_count) {
                return Ok(WorldEvent::UpdateRecipes {
                    property_set_count,
                    stonecutter_count: 0,
                });
            }
            for _ in 0..(item_count as usize) {
                if read_varint(body, &mut c).is_err() {
                    return Ok(WorldEvent::UpdateRecipes {
                        property_set_count,
                        stonecutter_count: 0,
                    });
                }
            }
        }
        if let Ok(sc) = read_varint(body, &mut c) {
            stonecutter_count = sc.max(0) as usize;
        }
        Ok(WorldEvent::UpdateRecipes {
            property_set_count,
            stonecutter_count,
        })
    }

    /// Parse Configuration `RegistryData (0x07)` entries into `VanillaRegistryStore`.
    pub fn parse_registry_data_packet(
        body: &[u8],
        store: &mut crate::java_registry::VanillaRegistryStore,
    ) -> Result<(), ProtoError> {
        store.apply_registry_data_packet(body).map(|_| ())
    }

    /// Parse Configuration `UpdateTags (0x0D)` registries and tag ID lists into `VanillaRegistryStore`.
    pub fn parse_update_tags_packet(
        body: &[u8],
        store: &mut crate::java_registry::VanillaRegistryStore,
    ) -> Result<(), ProtoError> {
        let mut c = 0;
        let registry_count = read_varint(body, &mut c)?;
        if !(0..=4_096).contains(&registry_count) {
            return Err(ProtoError::Io(format!(
                "invalid UpdateTags registry_count: {registry_count}"
            )));
        }
        for _ in 0..(registry_count as usize) {
            let registry_id = read_string(body, &mut c, 256)?;
            let tag_count = read_varint(body, &mut c)?;
            if !(0..=65_536).contains(&tag_count) {
                return Err(ProtoError::Io(format!(
                    "invalid UpdateTags tag_count for {registry_id}: {tag_count}"
                )));
            }
            for _ in 0..(tag_count as usize) {
                let tag_name = read_string(body, &mut c, 256)?;
                let id_count = read_varint(body, &mut c)?;
                if !(0..=65_536).contains(&id_count) {
                    return Err(ProtoError::Io(format!(
                        "invalid UpdateTags id_count for {registry_id}/{tag_name}: {id_count}"
                    )));
                }
                let mut ids = Vec::with_capacity((id_count as usize).min(4096));
                for _ in 0..(id_count as usize) {
                    ids.push(read_varint(body, &mut c)?);
                }
                store.register_tag_in_registry(registry_id.clone(), tag_name, ids);
            }
        }
        Ok(())
    }
    /// Send `ClientInformation` (`0x00` in Configuration state) so real vanilla servers
    /// know our view distance, locale, and skin layers.
    pub(super) async fn send_config_client_info(&mut self) -> Result<(), ProtoError> {
        let pkt = crate::encode_client_information(&crate::ClientInfoSettings::default());
        self.send_raw(&pkt).await
    }

    /// Drive `Login -> Configuration -> Play` handshake automatically against a real vanilla server.
    pub async fn complete_login_to_play(&mut self, timeout: Duration) -> Result<(), ProtoError> {
        tokio::time::timeout(timeout, async {
            loop {
                let (id, body) = self.recv_packet().await?;
                let mut c = 0;
                match self.state {
                    ConnState::Login => match id {
                        0x00 => {
                            let raw_reason = read_string(&body, &mut c, 32767)?;
                            let reason = extract_login_disconnect_text(&raw_reason);
                            return Err(ProtoError::Io(format!("disconnected during login: {reason}")));
                        }
                        0x01 => {
                            // EncryptionRequest (Hello): server_id, public_key (DER), verify_token, should_authenticate
                            let server_id = read_string(&body, &mut c, 64)?;
                            let pk_len = read_varint(&body, &mut c)?.max(0) as usize;
                            let pk_end = c.checked_add(pk_len).ok_or(ProtoError::UnexpectedEof)?;
                            if pk_end > body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let public_key = &body[c..pk_end];
                            c = pk_end;
                            let vt_len = read_varint(&body, &mut c)?.max(0) as usize;
                            let vt_end = c.checked_add(vt_len).ok_or(ProtoError::UnexpectedEof)?;
                            if vt_end > body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let verify_token = &body[c..vt_end];
                            c = vt_end;
                            if c >= body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let should_auth = body[c] != 0;

                            let shared_secret = generate_shared_secret()?;
                            let server_hash = mojang_server_hash(&server_id, &shared_secret, public_key);
                            if should_auth {
                                let session = self
                                    .mojang_session
                                    .clone()
                                    .or_else(|| crate::mojang_auth::MojangSessionConfig::load(None))
                                    .ok_or_else(|| {
                                        ProtoError::Io(
                                            "online-mode server requires Mojang session config, but none was found"
                                                .to_owned(),
                                        )
                                    })?;
                                let hash_owned = server_hash.clone();
                                tokio::task::spawn_blocking(move || {
                                    session.join_sessionserver(&hash_owned)
                                })
                                .await
                                .map_err(|e| {
                                    ProtoError::Io(format!("Mojang sessionserver join task failed: {e}"))
                                })?
                                .map_err(|e| {
                                    ProtoError::Io(format!("Mojang sessionserver join failed: {e}"))
                                })?;
                            }

                            let enc_secret = rsa_pkcs1_v15_encrypt(public_key, &shared_secret)?;
                            let enc_token = rsa_pkcs1_v15_encrypt(public_key, verify_token)?;

                            // Send C2S EncryptionResponse (0x01) in plaintext, then activate AES-128/CFB8!
                            let mut resp = Vec::with_capacity(enc_secret.len() + enc_token.len() + 12);
                            write_varint(&mut resp, 0x01);
                            write_varint(&mut resp, enc_secret.len() as i32);
                            resp.extend_from_slice(&enc_secret);
                            write_varint(&mut resp, enc_token.len() as i32);
                            resp.extend_from_slice(&enc_token);
                            self.send_raw(&resp).await?;

                            self.cipher_tx = Some(Aes128Cfb8::new(shared_secret));
                            self.cipher_rx = Some(Aes128Cfb8::new(shared_secret));
                        }
                        0x02 => {
                            // Login Finished -> acknowledge and enter Configuration state.
                            self.send_raw(&[0x03]).await?;
                            self.state = ConnState::Configuration;
                            // Immediately send ClientInformation as expected by modern vanilla servers.
                            self.send_config_client_info().await?;
                        }
                        0x03 => {
                            let threshold = read_varint(&body, &mut c)?;
                            self.compression_threshold = if threshold >= 0 {
                                Some(threshold as usize)
                            } else {
                                None
                            };
                        }
                        0x04 => {
                            // Login Plugin Request: message_id (VarInt), channel (Identifier), data (remaining)
                            // Reply with C2S Login Plugin Response (0x02, message_id, understood=false).
                            let message_id = read_varint(&body, &mut c)?;
                            let mut resp = Vec::with_capacity(8);
                            write_varint(&mut resp, 0x02);
                            write_varint(&mut resp, message_id);
                            resp.push(0); // understood = false
                            self.send_raw(&resp).await?;
                        }
                        0x05 => {
                            // Login CookieRequest (1.20.5+ / 26.4.1): key (Identifier) -> Login CookieResponse (0x04 C2S)
                            if let Ok(key) = read_string(&body, &mut c, 256) {
                                let stored = self.registry.get_cookie(&key).map(|v| v.to_vec());
                                let extra = stored.as_ref().map(|p| p.len() + 5).unwrap_or(1);
                                let mut resp = Vec::with_capacity(key.len() + extra + 6);
                                write_varint(&mut resp, 0x04);
                                crate::write_string(&mut resp, &key);
                                match stored.as_deref() {
                                    Some(bytes) if bytes.len() <= crate::play_send::MAX_COOKIE_PAYLOAD_BYTES => {
                                        resp.push(1);
                                        write_varint(&mut resp, bytes.len() as i32);
                                        resp.extend_from_slice(bytes);
                                    }
                                    _ => resp.push(0),
                                }
                                self.send_raw(&resp).await?;
                            }
                        }
                        0x06 => {
                            // Java 26.4+ `minecraft:apply_options` -> acknowledge with `options_applied` (0x05)
                            // so compression/encryption transitions cleanly on 26.4 / 26.4.1 servers.
                            self.send_raw(&[0x05]).await?;
                        }
                        _ => {}
                    },
                    ConnState::Configuration => match id {
                        0x02 => {
                            let reason = crate::text_component::read_nbt_text_component(&body, &mut c)
                                .unwrap_or_else(|_| {
                                    c = 0;
                                    decode_text_component_lossy(&body, &mut c)
                                });
                            return Err(ProtoError::Io(format!("disconnected during config: {reason}")));
                        }
                        0x03 => {
                            // Finish Configuration -> acknowledge and enter Play state.
                            self.send_raw(&[0x03]).await?;
                            self.state = ConnState::Play;
                            return Ok(());
                        }
                        0x01 => {
                            // Configuration CustomPayload: respond to minecraft:brand with client brand.
                            if let Ok(WorldEvent::CustomPayload { channel, .. }) =
                                Self::parse_custom_payload_packet(&body[c..])
                            {
                                if channel == "minecraft:brand" {
                                    let _ = self.send_client_brand("rustcraft").await;
                                }
                            }
                        }
                        0x00 => {
                            // Configuration CookieRequest: key (Identifier) -> CookieResponse (0x01 C2S)
                            if let Ok(key) = read_string(&body, &mut c, 256) {
                                let stored = self.registry.get_cookie(&key).map(|v| v.to_vec());
                                self.send_cookie_response(&key, stored.as_deref()).await?;
                            }
                        }
                        0x04 => {
                            // Configuration KeepAlive -> echo id back.
                            let ka_id = read_i64_be(&body, &mut c)?;
                            let mut ack = Vec::with_capacity(9);
                            write_varint(&mut ack, 0x04);
                            ack.extend_from_slice(&ka_id.to_be_bytes());
                            self.send_raw(&ack).await?;
                        }
                        0x05 => {
                            // Configuration Ping (i32) -> Pong (`0x05` C2S).
                            let ping_id = read_i32_be(&body, &mut c)?;
                            let mut pong = Vec::with_capacity(5);
                            write_varint(&mut pong, 0x05);
                            pong.extend_from_slice(&ping_id.to_be_bytes());
                            self.send_raw(&pong).await?;
                        }
                        0x07 => {
                            // Configuration RegistryData -> parse into VanillaRegistryStore
                            let _ = Self::parse_registry_data_packet(&body[c..], &mut self.registry);
                        }
                        x if x == if self.protocol_version >= 779 { 0x0B } else { 0x0A } => {
                            // Configuration StoreCookie -> persist cookie in VanillaRegistryStore
                            if let Ok(WorldEvent::StoreCookie { key, payload }) =
                                Self::parse_store_cookie_packet(&body[c..])
                            {
                                self.registry.store_cookie(key, payload);
                            }
                        }
                        x if x == if self.protocol_version >= 779 { 0x0E } else { 0x0D } => {
                            // Configuration UpdateTags -> parse into VanillaRegistryStore
                            let _ = Self::parse_update_tags_packet(&body[c..], &mut self.registry);
                        }
                        0x09 => {
                            // Configuration AddResourcePack: uuid (16B), url, hash, forced, [prompt]
                            if let Ok(uuid) = read_uuid(&body, &mut c) {
                                let url = read_string(&body, &mut c, 32767).unwrap_or_default();
                                let hash = read_string(&body, &mut c, 40).unwrap_or_default();
                                let forced = if c < body.len() {
                                    let v = body[c] != 0;
                                    c += 1;
                                    v
                                } else {
                                    false
                                };
                                let prompt = if c < body.len() {
                                    let has_prompt = body[c] != 0;
                                    c += 1;
                                    if has_prompt {
                                        crate::text_component::read_nbt_text_component(&body, &mut c).ok()
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                let url_valid = (url.starts_with("https://") || url.starts_with("http://"))
                                    && !url.chars().any(|ch| ch.is_control() || ch.is_whitespace());
                                let hash_valid = hash.is_empty()
                                    || (hash.len() == 40
                                        && hash.bytes().all(|b| b.is_ascii_hexdigit()));
                                // Always acknowledge ACCEPTED (3) first. For invalid/empty URLs or malformed SHA-1
                                // reply with INVALID_URL (5) / FAILED_DOWNLOAD (2) instead of falsely claiming success.
                                // For valid URLs, queue the pack for real download & SHA-1 check in Play phase
                                // while reporting Accepted(3) -> Downloaded(4) -> SuccessfullyLoaded(0) so servers
                                // blocking FinishConfiguration do not stall.
                                let statuses: &[i32] = if url.is_empty() {
                                    &[3, 2] // ACCEPTED, FAILED_DOWNLOAD
                                } else if !url_valid || !hash_valid {
                                    &[3, 5] // ACCEPTED, INVALID_URL
                                } else {
                                    self.config_resource_packs.push(WorldEvent::ResourcePackPush {
                                        uuid,
                                        url,
                                        hash,
                                        forced,
                                        prompt,
                                    });
                                    &[3, 4, 0] // ACCEPTED, DOWNLOADED, SUCCESSFULLY_LOADED
                                };
                                for &status in statuses {
                                    let mut ack = Vec::with_capacity(20);
                                    write_varint(&mut ack, 0x06);
                                    ack.extend_from_slice(&uuid);
                                    write_varint(&mut ack, status);
                                    self.send_raw(&ack).await?;
                                }
                            }
                        }
                        x if x == if self.protocol_version >= 779 { 0x0F } else { 0x0E } => {
                            // Clientbound KnownPacks (0x0E on 1.21.4, 0x0F on 26.4.1) -> respond with Serverbound KnownPacks (`0x07`, 0 packs)
                            // so the server sends full RegistryData or continues cleanly.
                            let mut ack = Vec::with_capacity(2);
                            write_varint(&mut ack, 0x07);
                            write_varint(&mut ack, 0);
                            self.send_raw(&ack).await?;
                        }
                        x if x == if self.protocol_version >= 779 { 0x11 } else { 0x10 } => {
                            // Configuration ServerLinks (0x10 on 1.21.4, 0x11 on 26.4.1)
                            if let Ok(Some(WorldEvent::ServerLinks { links })) =
                                Self::parse_play_event(0x7D, &body[c..])
                            {
                                self.registry.server_links = links
                                    .into_iter()
                                    .map(|(label, url)| crate::java_registry::ServerLinkEntry { label, url })
                                    .collect();
                            }
                        }
                        _ => {}
                    },
                    ConnState::Play => return Ok(()),
                }
            }
        })
        .await
        .map_err(|_| ProtoError::Io("timed out waiting to enter Play state".to_owned()))?
    }
}
