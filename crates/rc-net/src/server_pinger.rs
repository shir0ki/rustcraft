//! Non-blocking background Minecraft Java Edition Server List Ping (SLP) pinger.
//!
//! Pings all configured servers in `rustcraft.cfg` asynchronously on a helper
//! thread using `rc_proto::ping_server` so the Multiplayer screen displays live
//! `#RRGGBB` 2-line rich-text MOTD, `64x64` PNG server favicon, online/max player
//! counts, server version, and RTT ping in milliseconds.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(feature = "bedrock-experimental")]
use rc_proto::bedrock::ping_bedrock_server;
use rc_proto::text_component::{
    StyledTextSpan, flatten_text_component, parse_legacy_or_json_component, spans_plain_text,
};
use rc_proto::{JAVA_LATEST_PROTOCOL, JAVA_LATEST_VERSION, ServerEdition, ping_server};

#[derive(Clone, Debug)]
pub enum ServerPingStatus {
    Pinging,
    Online {
        latency_ms: u32,
        online: i32,
        max: i32,
        version: String,
        motd: String,
        motd_lines: [Vec<StyledTextSpan>; 2],
        favicon_rgba: Option<(u32, u32, Vec<u8>)>,
    },
    Offline(String),
}

#[derive(Default)]
pub struct ServerPinger {
    statuses: HashMap<usize, ServerPingStatus>,
    rx: Option<Receiver<(usize, ServerPingStatus)>>,
    pending_favicons: Vec<(usize, u32, u32, Vec<u8>)>,
}

impl ServerPinger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self, idx: usize) -> Option<&ServerPingStatus> {
        self.statuses.get(&idx)
    }

    /// Drain newly decoded `64x64` server favicons ready for GPU upload.
    pub fn take_pending_favicons(&mut self) -> Vec<(usize, u32, u32, Vec<u8>)> {
        std::mem::take(&mut self.pending_favicons)
    }

    /// Kick off parallel background pings for both Java (TCP SLP, with `_minecraft._tcp` SRV)
    /// and Bedrock (UDP RakNet) servers.
    pub fn ping_all(&mut self, targets: Vec<(usize, String, Option<u16>, ServerEdition)>) {
        self.statuses.clear();
        self.pending_favicons.clear();
        for &(idx, _, _, _) in &targets {
            self.statuses.insert(idx, ServerPingStatus::Pinging);
        }
        let (tx, rx) = mpsc::channel::<(usize, ServerPingStatus)>();
        self.rx = Some(rx);

        let _ = thread::Builder::new()
            .name("rc-slp-pinger".to_owned())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let mut handles = Vec::with_capacity(targets.len());
                    for (idx, host, port, edition) in targets {
                        let tx_i = tx.clone();
                        handles.push(tokio::spawn(async move {
                            let start = Instant::now();
                            let status = match edition {
                                ServerEdition::Java => {
                                    let (conn_host, conn_port) =
                                        rc_proto::srv_dns::resolve_java_endpoint(
                                            &host,
                                            port,
                                            Duration::from_millis(1200),
                                        )
                                        .await;
                                    match ping_server(
                                        &conn_host,
                                        conn_port,
                                        JAVA_LATEST_PROTOCOL,
                                        Duration::from_secs(3),
                                    )
                                    .await
                                    {
                                        Ok(json) => {
                                            let latency_ms =
                                                start.elapsed().as_millis().min(9999) as u32;
                                            parse_slp_status(&json, latency_ms)
                                        }
                                        Err(e) => ServerPingStatus::Offline(e.to_string()),
                                    }
                                }
                                #[cfg(not(feature = "bedrock-experimental"))]
                                ServerEdition::Bedrock => ServerPingStatus::Offline(
                                    "Bedrock requires --features bedrock-experimental".to_owned(),
                                ),
                                #[cfg(feature = "bedrock-experimental")]
                                ServerEdition::Bedrock => {
                                    let bport = port.unwrap_or(19132);
                                    match ping_bedrock_server(&host, bport, Duration::from_secs(3))
                                        .await
                                    {
                                        Ok(info) => {
                                            let latency_ms =
                                                start.elapsed().as_millis().min(9999) as u32;
                                            let comp = parse_legacy_or_json_component(&info.motd);
                                            let spans = flatten_text_component(&comp, &|_| None);
                                            let motd_lines = split_spans_two_lines(&spans);
                                            let plain = spans_plain_text(&spans);
                                            ServerPingStatus::Online {
                                                latency_ms,
                                                online: info.online_players,
                                                max: info.max_players,
                                                version: info.version_name,
                                                motd: plain,
                                                motd_lines,
                                                favicon_rgba: None,
                                            }
                                        }
                                        Err(e) => ServerPingStatus::Offline(e.to_string()),
                                    }
                                }
                            };
                            let _ = tx_i.send((idx, status));
                        }));
                    }
                    for h in handles {
                        let _ = h.await;
                    }
                });
            });
    }

    /// Drain completed ping results without blocking the render thread.
    pub fn poll(&mut self) {
        let Some(rx) = self.rx.as_ref() else {
            return;
        };
        while let Ok((idx, mut st)) = rx.try_recv() {
            if let ServerPingStatus::Online {
                ref mut favicon_rgba,
                ..
            } = st
            {
                if let Some((w, h, rgba)) = favicon_rgba.take() {
                    self.pending_favicons.push((idx, w, h, rgba));
                }
            }
            self.statuses.insert(idx, st);
        }
    }
}

/// Split flattened `StyledTextSpan`s on `\n` into up to 2 Vanilla Multiplayer MOTD lines.
fn split_spans_two_lines(spans: &[StyledTextSpan]) -> [Vec<StyledTextSpan>; 2] {
    let mut lines: [Vec<StyledTextSpan>; 2] = [Vec::new(), Vec::new()];
    let mut line_idx = 0usize;
    for sp in spans {
        let normalized = sp.text.replace("\r\n", "\n").replace("\\n", "\n");
        let mut parts = normalized.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() && line_idx < 2 {
                let mut cloned = sp.clone();
                cloned.text = first.to_owned();
                lines[line_idx].push(cloned);
            }
        }
        for rest in parts {
            line_idx = (line_idx + 1).min(1);
            if !rest.is_empty() {
                let mut cloned = sp.clone();
                cloned.text = rest.to_owned();
                lines[line_idx].push(cloned);
            }
        }
    }
    lines
}

/// Zero-dependency extraction of players/version/rich-text MOTD/64x64 favicon from a Minecraft SLP JSON payload.
pub fn parse_slp_status(json: &str, latency_ms: u32) -> ServerPingStatus {
    let online = extract_json_int(json, "\"online\"").unwrap_or(0);
    let max = extract_json_int(json, "\"max\"").unwrap_or(0);
    let version = extract_json_string_in_section(json, "\"version\"", "\"name\"")
        .unwrap_or_else(|| JAVA_LATEST_VERSION.to_owned());
    let raw_desc = extract_json_value(json, "\"description\"")
        .unwrap_or_else(|| "\"Vanilla Minecraft Server\"".to_owned());
    let comp = parse_legacy_or_json_component(&raw_desc);
    let spans = flatten_text_component(&comp, &|_| None);
    let motd_lines = split_spans_two_lines(&spans);
    let plain = spans_plain_text(&spans);
    let motd = if plain.trim().is_empty() {
        "Vanilla Minecraft Server".to_owned()
    } else {
        plain
    };
    let favicon_rgba = decode_favicon_rgba(json);
    ServerPingStatus::Online {
        latency_ms,
        online,
        max,
        version,
        motd,
        motd_lines,
        favicon_rgba,
    }
}

/// Extract a balanced JSON value (string, object, or array) following `"key":`.
fn extract_json_value(json: &str, key: &str) -> Option<String> {
    let pos = json.find(key)? + key.len();
    let rest = &json[pos..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let bytes = after.as_bytes();
    let first = *bytes.first()?;
    if first == b'"' {
        let mut i = 1usize;
        let mut esc = false;
        while i < bytes.len() {
            let b = bytes[i];
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                return Some(after[..=i].to_owned());
            }
            i += 1;
        }
        return None;
    }
    if first == b'{' || first == b'[' {
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        for (i, &b) in bytes.iter().enumerate() {
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
            } else {
                match b {
                    b'"' => in_str = true,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(after[..=i].to_owned());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

fn extract_json_int(json: &str, key: &str) -> Option<i32> {
    let pos = json.find(key)? + key.len();
    let rest = &json[pos..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let mut end = 0;
    for (i, b) in after.bytes().enumerate() {
        if (i == 0 && b == b'-') || b.is_ascii_digit() {
            end = i + 1;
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

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let pos = json.find(key)? + key.len();
    let rest = &json[pos..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_json_string_in_section(json: &str, section: &str, key: &str) -> Option<String> {
    let start = json.find(section)?;
    extract_json_string(&json[start..], key)
}

/// Decode a server's `data:image/png;base64,...` `64x64` favicon into RGBA8 pixels for GPU upload.
pub fn decode_favicon_rgba(slp_json: &str) -> Option<(u32, u32, Vec<u8>)> {
    let tag = "data:image/png;base64,";
    let start = slp_json.find(tag)? + tag.len();
    let end = slp_json[start..].find('"')? + start;
    let cleaned: String = slp_json[start..end]
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\\')
        .collect();
    let bytes = rc_proto::mojang_auth::base64_decode(&cleaned)?;
    const MAX_FAVICON_DIM: u32 = 256;
    const MAX_FAVICON_BUF_BYTES: usize = (MAX_FAVICON_DIM as usize) * (MAX_FAVICON_DIM as usize) * 4;
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: MAX_FAVICON_BUF_BYTES,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let hdr = reader.info();
    if hdr.width == 0
        || hdr.height == 0
        || hdr.width > MAX_FAVICON_DIM
        || hdr.height > MAX_FAVICON_DIM
    {
        return None;
    }
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_FAVICON_BUF_BYTES {
        return None;
    }
    let mut buf = vec![0u8; out_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let src = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 || w > MAX_FAVICON_DIM || h > MAX_FAVICON_DIM {
        return None;
    }
    let rgba_cap = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    let mut rgba = Vec::with_capacity(rgba_cap);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(src),
        png::ColorType::Rgb => {
            for px in src.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in src.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in src {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return None,
    }
    Some((w, h, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vanilla_slp_json_payload() {
        let sample = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":20,"online":7},"description":{"text":"§aRustCraft SMP"}}"#;
        match parse_slp_status(sample, 34) {
            ServerPingStatus::Online {
                latency_ms,
                online,
                max,
                version,
                motd,
                motd_lines,
                ..
            } => {
                assert_eq!(latency_ms, 34);
                assert_eq!((online, max), (7, 20));
                assert_eq!(version, "1.21.4");
                assert_eq!(motd, "RustCraft SMP");
                assert!(!motd_lines[0].is_empty());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn rejects_oversized_png_favicon_bomb() {
        // Minimal PNG with valid signature + IHDR claiming 65535x65535 RGBA (would be ~16 GiB unguarded).
        let mut png = Vec::new();
        png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]); // PNG signature
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&65535u32.to_be_bytes()); // width
        ihdr.extend_from_slice(&65535u32.to_be_bytes()); // height
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        // CRC32 over IHDR type+data
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in &ihdr {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        crc ^= 0xFFFF_FFFF;
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&crc.to_be_bytes());
        // Base64 encode
        const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for chunk in png.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            b64.push(TBL[((n >> 18) & 63) as usize] as char);
            b64.push(TBL[((n >> 12) & 63) as usize] as char);
            b64.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
            b64.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
        }
        let json = format!(r#"{{"favicon":"data:image/png;base64,{b64}"}}"#);
        assert!(decode_favicon_rgba(&json).is_none());
    }
}
