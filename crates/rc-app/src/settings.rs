//! Persistent client settings & multiplayer server list (`rustcraft.cfg`).
//! Zero extra dependencies: clean UTF-8 `key=value` format saved alongside world files.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
    pub username: String,
    pub edition: rc_proto::ServerEdition,
}

#[derive(Clone, Debug)]
pub struct ClientSettings {
    pub fov_deg: f32,
    pub mouse_sens: f32,
    pub shader_pack: String,
    pub upscaler: String,
    pub ui_theme: String,
    pub language: String,
    pub bloom_enabled: bool,
    pub music_enabled: bool,
    pub backend_override: Option<String>,
    pub servers: Vec<ServerEntry>,
}

impl Default for ClientSettings {
    fn default() -> Self {
        Self {
            fov_deg: 70.0,
            mouse_sens: 1.0,
            shader_pack: "bsl".to_owned(),
            upscaler: "off".to_owned(),
            ui_theme: if cfg!(target_os = "android") { "bedrock".to_owned() } else { "java".to_owned() },
            language: "zh_cn".to_owned(),
            bloom_enabled: true,
            music_enabled: true,
            backend_override: None,
            servers: vec![
                ServerEntry {
                    name: "LOCAL JAVA 26.4.1".to_owned(),
                    address: "127.0.0.1:25565".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Java,
                },
                ServerEntry {
                    name: "LOCAL BEDROCK 26.71".to_owned(),
                    address: "127.0.0.1:19132".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Bedrock,
                },
                ServerEntry {
                    name: "LAN JAVA SERVER".to_owned(),
                    address: "192.168.1.2:25565".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Java,
                },
            ],
        }
    }
}

impl ClientSettings {
    pub fn config_path_from_save(save_path: &Path) -> PathBuf {
        save_path.with_file_name("rustcraft.cfg")
    }

    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let Ok(content) = std::fs::read_to_string(path) else {
            return s;
        };
        let mut parsed_servers = Vec::new();
        let mut explicit_shader_pack = false;
        let mut legacy_bsl_enabled: Option<bool> = None;

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "fov_deg" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.fov_deg = f.clamp(50.0, 110.0);
                    }
                }
                "mouse_sens" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.mouse_sens = f.clamp(0.2, 3.0);
                    }
                }
                "shader_pack" => {
                    if !v.is_empty() {
                        s.shader_pack = v.to_ascii_lowercase();
                        explicit_shader_pack = true;
                    }
                }
                "bsl_enabled" => {
                    legacy_bsl_enabled = Some(v == "true" || v == "1");
                }
                "ui_theme" => {
                    if !v.is_empty() {
                        s.ui_theme = v.to_ascii_lowercase();
                    }
                }
                "language" => {
                    if !v.is_empty() {
                        s.language = v.to_ascii_lowercase();
                    }
                }
                "upscaler" => {
                    if !v.is_empty() {
                        s.upscaler = v.to_ascii_lowercase();
                    }
                }
                "bloom_enabled" => s.bloom_enabled = v == "true" || v == "1",
                "music_enabled" => s.music_enabled = v == "true" || v == "1",
                "gpu_backend" => {
                    if !v.is_empty() && !v.eq_ignore_ascii_case("auto") {
                        s.backend_override = Some(v.to_ascii_lowercase());
                    }
                }
                "server" => {
                    let parts: Vec<&str> = v.split('|').collect();
                    if parts.len() >= 2 {
                        let addr = parts[1].trim().to_owned();
                        let port = addr
                            .rsplit_once(':')
                            .and_then(|(_, p)| p.parse::<u16>().ok())
                            .unwrap_or(25565);
                        let edition = parts
                            .get(3)
                            .map(|e| rc_proto::ServerEdition::parse(e, port))
                            .unwrap_or_else(|| rc_proto::ServerEdition::from_port(port));
                        parsed_servers.push(ServerEntry {
                            name: parts[0].trim().to_owned(),
                            address: addr,
                            username: parts
                                .get(2)
                                .map(|u| u.trim().to_owned())
                                .filter(|u| !u.is_empty())
                                .unwrap_or_else(|| "RustCraftDev".to_owned()),
                            edition,
                        });
                    }
                }
                _ => {}
            }
        }
        if !explicit_shader_pack {
            if let Some(false) = legacy_bsl_enabled {
                s.shader_pack = "vanilla".to_owned();
            }
        }
        if !parsed_servers.is_empty() {
            s.servers = parsed_servers;
        }
        s
    }

    pub fn save(&self, path: &Path) {
        let mut out = String::from("# RustCraft Client Configuration\n");
        out.push_str(&format!("fov_deg={:.1}\n", self.fov_deg));
        out.push_str(&format!("mouse_sens={:.2}\n", self.mouse_sens));
        out.push_str(&format!("shader_pack={}\n", self.shader_pack));
        out.push_str(&format!("upscaler={}\n", self.upscaler));
        out.push_str(&format!("ui_theme={}\n", self.ui_theme));
        out.push_str(&format!("language={}\n", self.language));
        out.push_str(&format!("bloom_enabled={}\n", self.bloom_enabled));
        out.push_str(&format!("music_enabled={}\n", self.music_enabled));
        out.push_str(&format!(
            "gpu_backend={}\n",
            self.backend_override.as_deref().unwrap_or("auto")
        ));
        for srv in &self.servers {
            out.push_str(&format!(
                "server={}|{}|{}|{}\n",
                srv.name,
                srv.address,
                srv.username,
                srv.edition.id()
            ));
        }
        let _ = std::fs::write(path, out);
    }
}
