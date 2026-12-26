//! Zero-dependency pure-Rust RFC 2782 DNS SRV resolver for `_minecraft._tcp.<host>`.
//!
//! Vanilla Java Edition automatically resolves `_minecraft._tcp.<domain>` when the user
//! connects without an explicit non-default port. This module constructs a standard UDP
//! DNS SRV query (QTYPE=33, QCLASS=1) and parses the highest-priority SRV target + port.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

static SRV_TX_ID: AtomicU16 = AtomicU16::new(0x5243);
use tokio::net::UdpSocket;

/// Build a raw RFC 1035 DNS query packet for `QTYPE = SRV (33)`, `QCLASS = IN (1)`.
pub fn build_srv_query(domain: &str, tx_id: u16) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT=0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT=0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT=0

    for label in domain.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            continue;
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0); // Root label
    pkt.extend_from_slice(&33u16.to_be_bytes()); // QTYPE = SRV
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    pkt
}

/// Read a DNS name supporting RFC 1035 compression pointers (`0xC0`).
fn read_dns_name(buf: &[u8], offset: &mut usize) -> Option<String> {
    let mut labels = Vec::new();
    let mut pos = *offset;
    let mut jumped = false;
    let mut hops = 0usize;
    let mut total_wire_len = 0usize;

    loop {
        if pos >= buf.len() || hops > 32 {
            return None;
        }
        let len = buf[pos];
        if len == 0 {
            if !jumped {
                *offset = pos + 1;
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= buf.len() {
                return None;
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (buf[pos + 1] as usize);
            if !jumped {
                *offset = pos + 2;
                jumped = true;
            }
            pos = ptr;
            hops += 1;
            continue;
        }
        if (len & 0xC0) != 0 {
            return None;
        }
        let l = len as usize;
        total_wire_len = total_wire_len.saturating_add(l + 1);
        if total_wire_len > 255 {
            return None;
        }
        pos += 1;
        if pos + l > buf.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&buf[pos..pos + l]).into_owned());
        pos += l;
        if !jumped {
            *offset = pos;
        }
    }
    Some(labels.join("."))
}

/// Parse the best `(target_host, port)` from a DNS SRV response packet.
pub fn parse_srv_response(buf: &[u8], expected_tx_id: u16) -> Option<(String, u16)> {
    if buf.len() < 12 {
        return None;
    }
    let tx_id = u16::from_be_bytes([buf[0], buf[1]]);
    if tx_id != expected_tx_id {
        return None;
    }
    if (buf[2] & 0x80) == 0 {
        return None;
    }
    let rcode = buf[3] & 0x0F;
    if rcode != 0 {
        return None;
    }
    let qdcount = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let ancount = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    if ancount == 0 {
        return None;
    }

    let mut c = 12usize;
    for _ in 0..qdcount {
        read_dns_name(buf, &mut c)?;
        if c + 4 > buf.len() {
            return None;
        }
        c += 4; // QTYPE + QCLASS
    }

    let mut best: Option<(u16, u16, String, u16)> = None; // (priority, weight, target, port)
    for _ in 0..ancount {
        read_dns_name(buf, &mut c)?;
        if c + 10 > buf.len() {
            break;
        }
        let rtype = u16::from_be_bytes([buf[c], buf[c + 1]]);
        let rdlen = u16::from_be_bytes([buf[c + 8], buf[c + 9]]) as usize;
        c += 10;
        if c + rdlen > buf.len() {
            break;
        }
        let rdata_start = c;
        if rtype == 33 && rdlen >= 7 {
            let priority = u16::from_be_bytes([buf[c], buf[c + 1]]);
            let weight = u16::from_be_bytes([buf[c + 2], buf[c + 3]]);
            let port = u16::from_be_bytes([buf[c + 4], buf[c + 5]]);
            let mut name_c = c + 6;
            if let Some(target) = read_dns_name(buf, &mut name_c) {
                if name_c <= rdata_start + rdlen && !target.is_empty() && port > 0 {
                    let take = match &best {
                        None => true,
                        Some((bp, bw, _, _)) => priority < *bp || (priority == *bp && weight > *bw),
                    };
                    if take {
                        best = Some((priority, weight, target, port));
                    }
                }
            }
        }
        c = rdata_start + rdlen;
    }
    best.map(|(_, _, host, port)| (host, port))
}

/// Resolve `_minecraft._tcp.<host>` asynchronously via public UDP DNS (skips IP literals & localhost).
pub async fn resolve_minecraft_srv(host: &str, timeout: Duration) -> Option<(String, u16)> {
    let trimmed = host
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("localhost")
        || trimmed.parse::<IpAddr>().is_ok()
        || !trimmed.contains('.')
    {
        return None;
    }
    let query_name = format!("_minecraft._tcp.{trimmed}");
    let tx_id = SRV_TX_ID.fetch_add(1, Ordering::Relaxed);
    let pkt = build_srv_query(&query_name, tx_id);

    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    for resolver in ["1.1.1.1:53", "8.8.8.8:53"] {
        if sock.send_to(&pkt, resolver).await.is_err() {
            continue;
        }
        let mut resp = [0u8; 512];
        if let Ok(Ok((n, _))) = tokio::time::timeout(timeout, sock.recv_from(&mut resp)).await {
            if let Some(found) = parse_srv_response(&resp[..n], tx_id) {
                return Some(found);
            }
        }
    }
    None
}

/// N29 (v198): Resolve a Java server endpoint.
/// If no explicit `:port` was provided, queries `_minecraft._tcp.<host>` SRV first
/// and falls back to `(host, 25565)` when unavailable or for IP/localhost literals.
pub async fn resolve_java_endpoint(
    host: &str,
    explicit_port: Option<u16>,
    timeout: Duration,
) -> (String, u16) {
    let clean_host = host.trim().trim_matches(|c| c == '[' || c == ']');
    if let Some(port) = explicit_port {
        return (clean_host.to_owned(), port);
    }
    if let Some((srv_host, srv_port)) = resolve_minecraft_srv(clean_host, timeout).await {
        return (srv_host, srv_port);
    }
    (clean_host.to_owned(), 25565)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srv_query_and_response_roundtrip() {
        let q = build_srv_query("_minecraft._tcp.example.com", 0x1234);
        assert_eq!(&q[0..2], &[0x12, 0x34]);
        // Craft a minimal valid SRV response copying the question section
        let mut resp = q.clone();
        resp[2] = 0x81;
        resp[3] = 0x80;
        resp[7] = 1; // ANCOUNT = 1
        // Answer: pointer to offset 12 (0xC00C), type SRV (33), class IN (1), TTL 60, RDLEN
        resp.extend_from_slice(&[0xC0, 0x0C]);
        resp.extend_from_slice(&33u16.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&60u32.to_be_bytes());
        let mut rdata = Vec::new();
        rdata.extend_from_slice(&0u16.to_be_bytes()); // priority
        rdata.extend_from_slice(&5u16.to_be_bytes()); // weight
        rdata.extend_from_slice(&25577u16.to_be_bytes()); // port
        rdata.push(4);
        rdata.extend_from_slice(b"play");
        rdata.push(7);
        rdata.extend_from_slice(b"example");
        rdata.push(3);
        rdata.extend_from_slice(b"com");
        rdata.push(0);
        resp.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(&rdata);

        let parsed = parse_srv_response(&resp, 0x1234).expect("srv parsed");
        assert_eq!(parsed, ("play.example.com".to_owned(), 25577));
    }
}
