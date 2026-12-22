//! Non-blocking background Minecraft Java Edition Server List Ping (SLP) pinger.
//!
//! Pings all configured servers in `rustcraft.cfg` asynchronously on a helper
//! thread using `rc_proto::ping_server` so the Multiplayer screen displays live
//! MOTD, online/max player counts, server version, and RTT ping in milliseconds.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rc_proto::bedrock::ping_bedrock_server;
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
        favicon_rgb: Option<[[u8; 3]; 16]>,
    },
    Offline(String),
}

#[derive(Default)]
pub struct ServerPinger {
    statuses: HashMap<usize, ServerPingStatus>,
    rx: Option<Receiver<(usize, ServerPingStatus)>>,
}

impl ServerPinger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self, idx: usize) -> Option<&ServerPingStatus> {
        self.statuses.get(&idx)
    }

    /// Kick off parallel background pings for both Java (TCP SLP) and Bedrock (UDP RakNet) servers.
    pub fn ping_all(&mut self, targets: Vec<(usize, String, u16, ServerEdition)>) {
        self.statuses.clear();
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
                                    match ping_server(&host, port, JAVA_LATEST_PROTOCOL, Duration::from_secs(3)).await {
                                        Ok(json) => {
                                            let latency_ms = start.elapsed().as_millis().min(9999) as u32;
                                            parse_slp_status(&json, latency_ms)
                                        }
                                        Err(e) => ServerPingStatus::Offline(e.to_string()),
                                    }
                                }
                                ServerEdition::Bedrock => {
                                    match ping_bedrock_server(&host, port, Duration::from_secs(3)).await {
                                        Ok(info) => {
                                            let latency_ms = start.elapsed().as_millis().min(9999) as u32;
                                            ServerPingStatus::Online {
                                                latency_ms,
                                                online: info.online_players,
                                                max: info.max_players,
                                                version: info.version_name,
                                                motd: info.motd,
                                                favicon_rgb: None,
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
        while let Ok((idx, st)) = rx.try_recv() {
            self.statuses.insert(idx, st);
        }
    }
}

/// Zero-dependency extraction of players/version/motd from a Minecraft SLP JSON payload.
pub fn parse_slp_status(json: &str, latency_ms: u32) -> ServerPingStatus {
    let online = extract_json_int(json, "\"online\"").unwrap_or(0);
    let max = extract_json_int(json, "\"max\"").unwrap_or(0);
    let version = extract_json_string_in_section(json, "\"version\"", "\"name\"")
        .unwrap_or_else(|| JAVA_LATEST_VERSION.to_owned());
    let motd = extract_json_string_in_section(json, "\"description\"", "\"text\"")
        .or_else(|| extract_json_string(json, "\"description\""))
        .unwrap_or_else(|| "Vanilla Minecraft Server".to_owned());
    ServerPingStatus::Online {
        latency_ms,
        online,
        max,
        version,
        favicon_rgb: None, motd: rc_proto::text::strip_legacy_codes(&motd),
    }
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
    let body = &after[1..];
    let end = body.find('"')?;
    Some(body[..end].to_owned())
}

fn extract_json_string_in_section(json: &str, section: &str, key: &str) -> Option<String> {
    let start = json.find(section)?;
    extract_json_string(&json[start..], key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vanilla_slp_json_payload() {
        let sample = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":20,"online":7},"description":{"text":"§aRustCraft SMP"}}"#;
        match parse_slp_status(sample, 34) {
            ServerPingStatus::Online { latency_ms, online, max, version, motd, .. } => {
                assert_eq!(latency_ms, 34);
                assert_eq!((online, max), (7, 20));
                assert_eq!(version, "1.21.4");
                assert_eq!(motd, "RustCraft SMP");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}


/// Decode a server's `data:image/png;base64,...` favicon into a 4x4 RGB mosaic for the Multiplayer list.
pub fn decode_favicon_mosaic(slp_json: &str) -> Option<[[[f32; 3]; 4]; 4]> {
    let tag = "data:image/png;base64,";
    let start = slp_json.find(tag)? + tag.len();
    let end = slp_json[start..].find('"')? + start;
    let bytes = rc_proto::mojang_auth::base64_decode(&slp_json[start..end])?;
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let px = &buf[..info.buffer_size()];
    let bpp = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    let mut grid = [[[0.3f32; 3]; 4]; 4];
    for gy in 0..4 {
        for gx in 0..4 {
            let sx = ((gx as u32 * info.width) / 4).min(info.width.saturating_sub(1));
            let sy = ((gy as u32 * info.height) / 4).min(info.height.saturating_sub(1));
            let idx = ((sy * info.width + sx) as usize) * bpp;
            if idx + 2 < px.len() {
                grid[gy][gx] = [px[idx] as f32 / 255.0, px[idx + 1] as f32 / 255.0, px[idx + 2] as f32 / 255.0];
            }
        }
    }
    Some(grid)
}
