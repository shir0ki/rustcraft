//! Login, keep-alive, player position sync, respawn, abilities, transfer & disconnect packet decoders.

use crate::chunk::{read_f32_be, read_f64_be, read_i32_be, read_i64_be};
use crate::conn::VanillaClientConn;
use crate::text_component::{decode_network_text_component, decode_text_component_lossy};
use crate::{ProtoError, WorldEvent, read_string, read_varint};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlayerPositionSync {
    pub teleport_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub relatives: i32,
}

impl PlayerPositionSync {
    pub const REL_X: i32 = 0x01;
    pub const REL_Y: i32 = 0x02;
    pub const REL_Z: i32 = 0x04;
    pub const REL_Y_ROT: i32 = 0x08;
    pub const REL_X_ROT: i32 = 0x10;
    pub const REL_DELTA_X: i32 = 0x20;
    pub const REL_DELTA_Y: i32 = 0x40;
    pub const REL_DELTA_Z: i32 = 0x80;
    pub const REL_ROTATE_DELTA: i32 = 0x100;

    /// Apply relative bitmask flags to current client position/velocity/rotation.
    pub fn apply_to(
        &self,
        cur_pos: [f64; 3],
        cur_vel: [f64; 3],
        cur_yaw: f32,
        cur_pitch: f32,
    ) -> ([f64; 3], [f64; 3], f32, f32) {
        let pos = [
            if (self.relatives & Self::REL_X) != 0 {
                cur_pos[0] + self.x
            } else {
                self.x
            },
            if (self.relatives & Self::REL_Y) != 0 {
                cur_pos[1] + self.y
            } else {
                self.y
            },
            if (self.relatives & Self::REL_Z) != 0 {
                cur_pos[2] + self.z
            } else {
                self.z
            },
        ];
        let yaw = if (self.relatives & Self::REL_Y_ROT) != 0 {
            cur_yaw + self.yaw
        } else {
            self.yaw
        };
        let pitch = if (self.relatives & Self::REL_X_ROT) != 0 {
            (cur_pitch + self.pitch).clamp(-90.0, 90.0)
        } else {
            self.pitch.clamp(-90.0, 90.0)
        };
        let (mut vx, vy, mut vz) = (
            if (self.relatives & Self::REL_DELTA_X) != 0 {
                cur_vel[0] + self.vx
            } else {
                self.vx
            },
            if (self.relatives & Self::REL_DELTA_Y) != 0 {
                cur_vel[1] + self.vy
            } else {
                self.vy
            },
            if (self.relatives & Self::REL_DELTA_Z) != 0 {
                cur_vel[2] + self.vz
            } else {
                self.vz
            },
        );
        if (self.relatives & Self::REL_ROTATE_DELTA) != 0 {
            let (s, c) = f64::from(yaw - cur_yaw).to_radians().sin_cos();
            let rvx = vx * c - vz * s;
            let rvz = vx * s + vz * c;
            vx = rvx;
            vz = rvz;
        }
        (pos, [vx, vy, vz], yaw, pitch)
    }
}

impl VanillaClientConn {
    pub fn parse_player_position_sync(body: &[u8]) -> Result<PlayerPositionSync, ProtoError> {
        let mut c = 0;
        let teleport_id = read_varint(body, &mut c)?;
        let x = read_f64_be(body, &mut c)?;
        let y = read_f64_be(body, &mut c)?;
        let z = read_f64_be(body, &mut c)?;
        let vx = read_f64_be(body, &mut c)?;
        let vy = read_f64_be(body, &mut c)?;
        let vz = read_f64_be(body, &mut c)?;
        let yaw = read_f32_be(body, &mut c)?;
        let pitch = read_f32_be(body, &mut c)?;
        let relatives = read_i32_be(body, &mut c)?;
        if !x.is_finite()
            || !y.is_finite()
            || !z.is_finite()
            || !vx.is_finite()
            || !vy.is_finite()
            || !vz.is_finite()
            || !yaw.is_finite()
            || !pitch.is_finite()
        {
            return Err(ProtoError::UnexpectedEof);
        }
        Ok(PlayerPositionSync {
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
        })
    }

    /// Strictly parse `SectionBlocksUpdate` (`0x4D` on 769, `0x4E` multi-block) with bounded allocation.
    pub(super) fn parse_system_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x21 => {
                // disconnect (text component NBT or string)
                let (comp, reason) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::Disconnect {
                    reason,
                    component: Some(comp),
                }))
            }
            0x2E => {
                // keep_alive (i64)
                let id = read_i64_be(body, &mut c)?;
                Ok(Some(WorldEvent::KeepAlive { id }))
            }
            0x33 => {
                // login (26.4.1 official): entity_id (i32) at byte 0
                Self::parse_system_event(0x2C, body)
            }
            0x3F => {
                // ping (26.4.1 Play S2C): id (i32) -> must echo C2S Pong (0x2D)
                let id = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::Ping { id }))
            }
            0x42 => {
                // player_abilities (26.4.1 official): flags, fly_speed, fov_modifier
                Self::parse_system_event(0x39, body)
            }
            0x4A => {
                let p = Self::parse_player_position_sync(body)?;
                Ok(Some(WorldEvent::Teleport {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    vx: p.vx,
                    vy: p.vy,
                    vz: p.vz,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    relatives: p.relatives,
                    teleport_id: p.teleport_id,
                }))
            }
            0x6B => {
                // set_health: health (f32), food (VarInt), saturation (f32)
                let health = read_f32_be(body, &mut c)?;
                let food = read_varint(body, &mut c)?;
                let saturation = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HealthUpdate {
                    health,
                    food,
                    saturation,
                }))
            }
            0x55 => {
                // respawn (26.4.1): dimension_type (VarInt), dimension_name (String)
                let dim_type = read_varint(body, &mut c)?;
                let dimension_name = read_string(body, &mut c, 256)?;
                Ok(Some(WorldEvent::DimensionRespawn {
                    dimension_type_id: Some(dim_type),
                    dimension_name,
                }))
            }
            0x6A => {
                // set_experience (26.4.1): progress (f32), level (VarInt), total_xp (VarInt)
                let progress = read_f32_be(body, &mut c)?;
                let level = read_varint(body, &mut c)?;
                let total_xp = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ExperienceUpdate {
                    progress,
                    level,
                    total_xp,
                }))
            }
            0x16 => {
                // cookie_request (Play)
                Ok(Some(Self::parse_cookie_request_packet(body)?))
            }
            0x19 => {
                // custom_payload (Play)
                Ok(Some(Self::parse_custom_payload_packet(body)?))
            }
            0x25 => {
                // explode (26.4.1 official): center + optional player_knockback
                Ok(Some(Self::parse_explode_packet(body)?))
            }
            0x79 => {
                // start_configuration (26.4.1 official)
                Ok(Some(WorldEvent::StartConfiguration))
            }
            0x7B => {
                // store_cookie (26.4.1 official)
                Ok(Some(Self::parse_store_cookie_packet(body)?))
            }
            0x85 => {
                // transfer (26.4.1 official)
                Ok(Some(Self::parse_transfer_packet(body)?))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn parse_system_event(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x70 => {
                // StartConfiguration (Java 1.21.4 Play S2C)
                Ok(Some(WorldEvent::StartConfiguration))
            }
            0x48 => {
                // RemoveResourcePack (Java Play S2C): has_uuid (bool), [uuid (16B)]
                let has_uuid = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let uuid = if has_uuid && c + 16 <= body.len() {
                    let mut u = [0u8; 16];
                    u.copy_from_slice(&body[c..c + 16]);
                    Some(u)
                } else {
                    None
                };
                Ok(Some(WorldEvent::ResourcePackPop { uuid }))
            }
            0x4A => {
                // AddResourcePack (Java Play S2C): uuid (16B), url, hash, forced, has_prompt, [prompt]
                if c + 16 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let mut uuid = [0u8; 16];
                uuid.copy_from_slice(&body[c..c + 16]);
                c += 16;
                let url = read_string(body, &mut c, 32767).unwrap_or_default();
                let hash = read_string(body, &mut c, 64).unwrap_or_default();
                let forced = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let has_prompt = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let prompt = if has_prompt {
                    let start = c;
                    Some(
                        crate::text_component::read_nbt_text_component(body, &mut c)
                            .unwrap_or_else(|_| {
                                c = start;
                                decode_text_component_lossy(body, &mut c)
                            }),
                    )
                } else {
                    None
                };
                Ok(Some(WorldEvent::ResourcePackPush {
                    uuid,
                    url,
                    hash,
                    forced,
                    prompt,
                }))
            }
            0x16 => Ok(Some(Self::parse_cookie_request_packet(body)?)),
            0x19 => Ok(Some(Self::parse_custom_payload_packet(body)?)),
            0x76 => Ok(Some(Self::parse_store_cookie_packet(body)?)),
            0x7E => Ok(Some(Self::parse_update_recipes_packet(body)?)),
            0x1D => {
                let (comp, reason) = decode_network_text_component(body, &mut c);
                Ok(Some(WorldEvent::Disconnect {
                    reason,
                    component: Some(comp),
                }))
            }
            0x2C => {
                // Login (Play, 1.21.4): entity_id (i32) at byte 0
                let entity_id = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::Login { entity_id }))
            }
            0x27 => Ok(Some(WorldEvent::KeepAlive {
                id: read_i64_be(body, &mut c)?,
            })),
            0x36 => Ok(Some(WorldEvent::Ping {
                id: read_i32_be(body, &mut c)?,
            })),
            0x41 => {
                let p = Self::parse_player_position_sync(body)?;
                Ok(Some(WorldEvent::Teleport {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    vx: p.vx,
                    vy: p.vy,
                    vz: p.vz,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    relatives: p.relatives,
                    teleport_id: p.teleport_id,
                }))
            }
            0x39 => {
                // PlayerAbilities (Java Play S2C): flags(u8), fly_speed(f32), fov_modifier(f32)
                if c + 9 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let flags = body[c];
                c += 1;
                let fly_speed = read_f32_be(body, &mut c)?;
                let fov_modifier = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::PlayerAbilities {
                    flags,
                    fly_speed,
                    fov_modifier,
                }))
            }
            0x7A => {
                // Transfer (Java 1.20.5-1.21.4 Play S2C): host(String), port(VarInt)
                Ok(Some(Self::parse_transfer_packet(body)?))
            }
            0x4B => {
                // Respawn (1.21.4): dimension_type (VarInt), dimension_name (String)
                let dim_type = read_varint(body, &mut c)?;
                let dimension_name = read_string(body, &mut c, 256)?;
                Ok(Some(WorldEvent::DimensionRespawn {
                    dimension_type_id: Some(dim_type),
                    dimension_name,
                }))
            }
            0x60 => {
                // SetExperience (1.21.4): progress (f32), level (VarInt), total_xp (VarInt)
                let progress = read_f32_be(body, &mut c)?;
                let level = read_varint(body, &mut c)?;
                let total_xp = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ExperienceUpdate {
                    progress,
                    level,
                    total_xp,
                }))
            }
            0x61 => {
                // SetHealth (1.21.4): health (f32), food (VarInt), food_saturation (f32)
                let health = read_f32_be(body, &mut c)?;
                let food = read_varint(body, &mut c)?;
                let saturation = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HealthUpdate {
                    health,
                    food,
                    saturation,
                }))
            }
            _ => Ok(None),
        }
    }

    /// F35 (v115): Decode Java `Transfer` (`0x7A` on 769 / `0x85` on 779) with strict host & port validation.
    pub fn parse_transfer_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let raw_host = read_string(body, &mut c, 256)?;
        let host = raw_host.trim();
        if host.is_empty() {
            return Err(ProtoError::Io("invalid Transfer host: empty".to_owned()));
        }
        let raw_port = read_varint(body, &mut c)?;
        if !(1..=65535).contains(&raw_port) {
            return Err(ProtoError::Io(format!("invalid Transfer port: {raw_port}")));
        }
        Ok(WorldEvent::TransferServer {
            host: host.to_owned(),
            port: raw_port as u16,
        })
    }
}

#[cfg(test)]
mod resource_pack_tests {
    use super::*;
    use crate::{write_string, write_varint};

    #[test]
    fn decodes_add_and_remove_resource_pack_packets() {
        let uuid = [0xABu8; 16];
        let mut add_body = Vec::new();
        add_body.extend_from_slice(&uuid);
        write_string(&mut add_body, "https://example.com/server-pack.zip");
        write_string(&mut add_body, "0123456789abcdef0123456789abcdef01234567");
        add_body.push(1); // forced = true
        add_body.push(0); // has_prompt = false

        let ev = VanillaClientConn::parse_system_event(0x4A, &add_body)
            .expect("decode AddResourcePack")
            .expect("WorldEvent");
        match ev {
            WorldEvent::ResourcePackPush {
                uuid: got_uuid,
                url,
                hash,
                forced,
                prompt,
            } => {
                assert_eq!(got_uuid, uuid);
                assert_eq!(url, "https://example.com/server-pack.zip");
                assert_eq!(hash, "0123456789abcdef0123456789abcdef01234567");
                assert!(forced);
                assert!(prompt.is_none());
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let mut rm_body = Vec::new();
        rm_body.push(1); // has_uuid = true
        rm_body.extend_from_slice(&uuid);
        let ev2 = VanillaClientConn::parse_system_event(0x48, &rm_body)
            .expect("decode RemoveResourcePack")
            .expect("WorldEvent");
        assert!(matches!(ev2, WorldEvent::ResourcePackPop { uuid: Some(u) } if u == uuid));

        // Verify ResourcePackResponse wire encoding for 26.4.1 (protocol 779)
        let resp = crate::play_send::encode_resource_pack_response(
            779,
            uuid,
            crate::play_send::ResourcePackResponseStatus::Accepted as i32,
        );
        let mut expected_prefix = Vec::new();
        write_varint(&mut expected_prefix, 0x32);
        assert_eq!(&resp[..expected_prefix.len()], &expected_prefix[..]);
        assert_eq!(
            &resp[expected_prefix.len()..expected_prefix.len() + 16],
            &uuid
        );
    }
}

#[cfg(test)]
mod f35_transfer_cookie_brand_tests {
    use super::*;
    use crate::{write_string, write_varint};

    #[test]
    fn decodes_transfer_and_rejects_invalid_host_or_port() {
        let mut ok_body = Vec::new();
        write_string(&mut ok_body, "play.example.org");
        write_varint(&mut ok_body, 25565);

        let ev_769 = VanillaClientConn::parse_system_event(0x7A, &ok_body)
            .expect("decode 769 Transfer")
            .expect("TransferServer");
        assert!(matches!(
            ev_769,
            WorldEvent::TransferServer { ref host, port: 25565 } if host == "play.example.org"
        ));

        let ev_779 = VanillaClientConn::parse_system_event_779(0x85, &ok_body)
            .expect("decode 779 Transfer")
            .expect("TransferServer");
        assert!(matches!(
            ev_779,
            WorldEvent::TransferServer { ref host, port: 25565 } if host == "play.example.org"
        ));

        let mut empty_host = Vec::new();
        write_string(&mut empty_host, "   ");
        write_varint(&mut empty_host, 25565);
        assert!(VanillaClientConn::parse_transfer_packet(&empty_host).is_err());

        let mut bad_port = Vec::new();
        write_string(&mut bad_port, "play.example.org");
        write_varint(&mut bad_port, 0);
        assert!(VanillaClientConn::parse_transfer_packet(&bad_port).is_err());

        let mut huge_port = Vec::new();
        write_string(&mut huge_port, "play.example.org");
        write_varint(&mut huge_port, 70000);
        assert!(VanillaClientConn::parse_transfer_packet(&huge_port).is_err());
    }

    #[test]
    fn decodes_store_cookie_cookie_request_and_brand_payload() {
        let mut sc = Vec::new();
        write_string(&mut sc, "rustcraft:session");
        write_varint(&mut sc, 4);
        sc.extend_from_slice(b"v115");

        let ev_769 = VanillaClientConn::parse_system_event(0x76, &sc)
            .unwrap()
            .unwrap();
        let ev_779 = VanillaClientConn::parse_system_event_779(0x7B, &sc)
            .unwrap()
            .unwrap();
        for ev in [ev_769, ev_779] {
            assert!(matches!(
                ev,
                WorldEvent::StoreCookie { ref key, ref payload }
                    if key == "rustcraft:session" && payload == b"v115"
            ));
        }

        let mut cr = Vec::new();
        write_string(&mut cr, "rustcraft:session");
        let req = VanillaClientConn::parse_system_event_779(0x16, &cr)
            .unwrap()
            .unwrap();
        assert!(matches!(req, WorldEvent::CookieRequest { ref key } if key == "rustcraft:session"));

        let mut cp = Vec::new();
        write_string(&mut cp, "minecraft:brand");
        write_string(&mut cp, "vanilla");
        let brand = VanillaClientConn::parse_system_event_779(0x19, &cp)
            .unwrap()
            .unwrap();
        assert!(
            matches!(brand, WorldEvent::CustomPayload { ref channel, .. } if channel == "minecraft:brand")
        );
    }
}
