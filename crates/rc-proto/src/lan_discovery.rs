//! Dual-Edition LAN World Auto-Discovery (strictly separated Java vs. Bedrock).
//!
//! - **Java Edition**: Listens for Vanilla LAN announcements on UDP multicast
//!   `224.0.2.60:4445` (`[MOTD]...[/MOTD][AD]<port>[/AD]`).
//! - **Bedrock Edition**: Broadcasts RakNet `UnconnectedPing (0x01)` to
//!   `255.255.255.255:19132` and parses `UnconnectedPong (0x1C)` `MCPE;...` banners.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use crate::ServerEdition;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanServer {
    pub edition: ServerEdition,
    pub motd: String,
    pub host: String,
    pub port: u16,
}

/// Parse a Vanilla Java Edition LAN multicast payload `[MOTD]...[/MOTD][AD]25565[/AD]`.
pub fn parse_java_lan_announcement(payload: &str, sender_ip: &str) -> Option<LanServer> {
    let motd_start = payload.find("[MOTD]")? + 6;
    let motd_end = payload[motd_start..].find("[/MOTD]")? + motd_start;
    let ad_start = payload.find("[AD]")? + 4;
    let ad_end = payload[ad_start..].find("[/AD]")? + ad_start;
    let motd = payload[motd_start..motd_end].trim().to_owned();
    let port: u16 = payload[ad_start..ad_end].trim().parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(LanServer {
        edition: ServerEdition::Java,
        motd: if motd.is_empty() { "LAN World".to_owned() } else { motd },
        host: sender_ip.to_owned(),
        port,
    })
}

/// Parse a RakNet `UnconnectedPong (0x1C)` payload into a Bedrock LAN server entry.
pub fn parse_bedrock_lan_pong(buf: &[u8], sender_ip: &str) -> Option<LanServer> {
    if buf.len() < 35 || buf[0] != 0x1C {
        return None;
    }
    let str_len = u16::from_be_bytes([buf[33], buf[34]]) as usize;
    if 35 + str_len > buf.len() {
        return None;
    }
    let banner = std::str::from_utf8(&buf[35..35 + str_len]).ok()?;
    let parts: Vec<&str> = banner.split(';').collect();
    if parts.len() < 2 || !parts[0].eq_ignore_ascii_case("MCPE") {
        return None;
    }
    let motd = parts[1].trim().to_owned();
    let port = parts
        .get(10)
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(19132);
    Some(LanServer {
        edition: ServerEdition::Bedrock,
        motd: if motd.is_empty() { "Bedrock LAN World".to_owned() } else { motd },
        host: sender_ip.to_owned(),
        port,
    })
}

/// Perform a short non-blocking scan for LAN worlds of the requested edition only.
pub fn scan_lan_once(edition: ServerEdition, listen_window: Duration) -> Vec<LanServer> {
    let mut found = Vec::new();
    match edition {
        ServerEdition::Java => {
            let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 4445)) else {
                return found;
            };
            let _ = sock.join_multicast_v4(&Ipv4Addr::new(224, 0, 2, 60), &Ipv4Addr::UNSPECIFIED);
            let _ = sock.set_read_timeout(Some(listen_window));
            let mut buf = [0u8; 512];
            if let Ok((n, addr)) = sock.recv_from(&mut buf) {
                if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                    if let Some(srv) = parse_java_lan_announcement(text, &addr.ip().to_string()) {
                        found.push(srv);
                    }
                }
            }
        }
        ServerEdition::Bedrock => {
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
                return found;
            };
            let _ = sock.set_broadcast(true);
            let _ = sock.set_read_timeout(Some(listen_window));
            let mut ping = Vec::with_capacity(33);
            ping.push(0x01);
            ping.extend_from_slice(&0i64.to_be_bytes());
            ping.extend_from_slice(&crate::bedrock::RAKNET_MAGIC);
            ping.extend_from_slice(&0x0052_434C_414E_u64.to_be_bytes());
            let _ = sock.send_to(&ping, "255.255.255.255:19132");
            let mut buf = [0u8; 1024];
            if let Ok((n, addr)) = sock.recv_from(&mut buf) {
                if let Some(srv) = parse_bedrock_lan_pong(&buf[..n], &addr.ip().to_string()) {
                    found.push(srv);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_java_lan_multicast_string() {
        let srv = parse_java_lan_announcement("[MOTD]Alex's World[/MOTD][AD]51234[/AD]", "192.168.1.42")
            .expect("java lan");
        assert_eq!(srv.edition, ServerEdition::Java);
        assert_eq!(srv.motd, "Alex's World");
        assert_eq!(srv.host, "192.168.1.42");
        assert_eq!(srv.port, 51234);
    }

    #[test]
    fn parses_bedrock_lan_pong_packet() {
        let banner = b"MCPE;Dorm Survival;2259;26.71;1;8;12345;World;Survival;1;19132;19133;";
        let mut pkt = vec![0x1C; 35];
        pkt[33..35].copy_from_slice(&(banner.len() as u16).to_be_bytes());
        pkt.extend_from_slice(banner);
        let srv = parse_bedrock_lan_pong(&pkt, "192.168.1.50").expect("bedrock lan");
        assert_eq!(srv.edition, ServerEdition::Bedrock);
        assert_eq!(srv.motd, "Dorm Survival");
        assert_eq!(srv.port, 19132);
    }
}
