//! Client settings persistence, atomic writes, and corrupted-file recovery.

use rc_data::shader_pack_meta::{ShaderOptionValue, ShaderOptionValues};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::ServerEntry;
use super::audio::AudioSettings;
use super::controls::{ControlSettings, KEYBIND_DEFS};
use super::video::VideoSettings;

static SETTINGS_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static CORRUPTED_BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);
const MAX_CORRUPTED_BACKUPS: usize = 5;

/// List existing rotated `<filename>.corrupted.<ts>.<seq>.bak` backups in chronological order.
pub fn list_corrupted_backups(path: &Path) -> Vec<PathBuf> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rustcraft.cfg");
    let prefix = format!("{name}.corrupted.");
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut matches: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
                .unwrap_or(false)
        })
        .collect();
    matches.sort();
    matches
}

/// F36 / Track D1: Return the latest rotated corrupted backup path if one exists,
/// otherwise compute `<filename>.corrupted.bak`.
#[allow(dead_code)]
pub fn corrupted_backup_path(path: &Path) -> PathBuf {
    if let Some(latest) = list_corrupted_backups(path).pop() {
        return latest;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rustcraft.cfg");
    path.with_file_name(format!("{name}.corrupted.bak"))
}

fn next_rotated_corrupted_backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rustcraft.cfg");
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = CORRUPTED_BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{name}.corrupted.{ts_ms:016}.{seq:06}.bak"))
}

fn prune_old_corrupted_backups(path: &Path) {
    let backups = list_corrupted_backups(path);
    if backups.len() > MAX_CORRUPTED_BACKUPS {
        let remove_count = backups.len() - MAX_CORRUPTED_BACKUPS;
        for old in backups.into_iter().take(remove_count) {
            let _ = fs::remove_file(old);
        }
    }
}

fn backup_corrupted_file(path: &Path, reason: &str) -> Option<PathBuf> {
    let backup = next_rotated_corrupted_backup_path(path);
    let moved = match fs::rename(path, &backup) {
        Ok(()) => Ok(()),
        Err(rename_err) => fs::copy(path, &backup)
            .and_then(|_| fs::remove_file(path))
            .map_err(|copy_err| format!("rename={rename_err}; copy_remove={copy_err}")),
    };
    match moved {
        Ok(()) => {
            prune_old_corrupted_backups(path);
            log::warn!(
                "[rc-settings] corrupted file '{}' ({reason}); backed up to '{}' and restored defaults",
                path.display(),
                backup.display()
            );
            Some(backup)
        }
        Err(err) => {
            log::warn!(
                "[rc-settings] corrupted file '{}' ({reason}); failed to create backup '{}': {err}",
                path.display(),
                backup.display()
            );
            None
        }
    }
}

pub(crate) fn atomic_replace_file(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    crate::platform::atomic_replace_file(tmp, dst)
}

/// F36 (v116): Atomically persist UTF-8 text via sibling `.tmp` + `sync_all` + `atomic_replace_file`.
fn write_atomic_file(path: &Path, fallback_name: &str, payload: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let seq = SETTINGS_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(fallback_name);
    let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    atomic_replace_file(&tmp, path)
}

/// Zero-dependency structural validation for `settings.json` object syntax.
fn is_valid_json_object_syntax(raw: &str) -> bool {
    if raw.contains('\0') {
        return false;
    }
    let trimmed = raw.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return false;
    }
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for ch in trimmed.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' | '[' => stack.push(ch),
            '}' => {
                if stack.pop() != Some('{') {
                    return false;
                }
            }
            ']' if stack.pop() != Some('[') => {
                return false;
            }
            _ => {}
        }
    }
    !in_string && !escaped && stack.is_empty()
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
    pub video: VideoSettings,
    pub audio: AudioSettings,
    pub controls: ControlSettings,
    pub servers: Vec<ServerEntry>,
    pub selected_resource_packs: Vec<String>,
    /// W79: Per-shader-pack user option overrides persisted to `rustcraft.cfg` & `settings.json`.
    pub shader_options: BTreeMap<String, ShaderOptionValues>,
    /// N46 (v215): Persisted window geometry & fullscreen state (`settings.json`).
    pub window_width: u32,
    pub window_height: u32,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_maximized: bool,
    pub window_fullscreen: bool,
    /// N51 (v220): HTTP proxy configuration (`auto` | `direct` | `manual`) + manual proxy URL.
    pub http_proxy_mode: String,
    pub http_proxy_url: String,
    /// F28 (v108): Locally blocked/muted players persisted in `rustcraft.cfg`.
    pub muted_players: Vec<String>,
    /// Authoritative muted player UUIDs persisted in `rustcraft.cfg` & `settings.json`.
    pub muted_uuids: Vec<[u8; 16]>,
    /// Optional asset download mirror base URL persisted in `rustcraft.cfg` & `settings.json`.
    pub asset_mirror_url: String,
    /// Optional local custom JAR / launcher asset directory persisted in `rustcraft.cfg` & `settings.json`.
    pub custom_asset_source: String,
}

impl Default for ClientSettings {
    fn default() -> Self {
        Self {
            fov_deg: 70.0,
            mouse_sens: 1.0,
            shader_pack: "vanilla".to_owned(),
            upscaler: "off".to_owned(),
            ui_theme: if cfg!(target_os = "android") {
                "bedrock".to_owned()
            } else {
                "java".to_owned()
            },
            language: "zh_cn".to_owned(),
            bloom_enabled: true,
            music_enabled: true,
            backend_override: None,
            video: VideoSettings::default(),
            audio: AudioSettings::default(),
            controls: ControlSettings::default(),
            selected_resource_packs: Vec::new(),
            shader_options: BTreeMap::new(),
            window_width: 1280,
            window_height: 720,
            window_x: None,
            window_y: None,
            window_maximized: false,
            window_fullscreen: false,
            http_proxy_mode: "auto".to_owned(),
            http_proxy_url: String::new(),
            muted_players: Vec::new(),
            muted_uuids: Vec::new(),
            asset_mirror_url: String::new(),
            custom_asset_source: String::new(),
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

pub(crate) fn encode_uuid_hex(uuid: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in uuid {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub(crate) fn decode_uuid_hex(raw: &str) -> Option<[u8; 16]> {
    let hex: String = raw.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

impl ClientSettings {
    pub fn config_path_from_save(save_path: &Path) -> PathBuf {
        save_path.with_file_name("rustcraft.cfg")
    }

    pub fn shader_option_values(&self, pack_id: &str) -> ShaderOptionValues {
        self.shader_options
            .get(&pack_id.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    pub fn shader_option_values_mut(&mut self, pack_id: &str) -> &mut ShaderOptionValues {
        self.shader_options
            .entry(pack_id.to_ascii_lowercase())
            .or_default()
    }

    pub fn reset_shader_options(&mut self, pack_id: &str) {
        self.shader_options.remove(&pack_id.to_ascii_lowercase());
    }

    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        if path.exists() {
            let bytes = match fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    log::warn!(
                        "[rc-settings] failed to read '{}': {e}; using defaults",
                        path.display()
                    );
                    return s;
                }
            };
            let content = match String::from_utf8(bytes) {
                Ok(text) if !text.contains('\0') => text,
                Ok(_) => {
                    backup_corrupted_file(path, "contains NUL bytes");
                    return s;
                }
                Err(e) => {
                    backup_corrupted_file(path, &format!("invalid UTF-8: {e}"));
                    return s;
                }
            };
            let mut parsed_servers = Vec::new();
            let mut explicit_shader_pack = false;
            let mut valid_entries = 0usize;
            let mut malformed_lines = 0usize;

            for line in content.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else {
                    malformed_lines += 1;
                    continue;
                };
                let k = k.trim();
                let v = v.trim();
                if k.is_empty() {
                    malformed_lines += 1;
                    continue;
                }
                valid_entries += 1;
                match k {
                    "fov_deg" => {
                        if let Ok(f) = v.parse::<f32>() {
                            if f.is_finite() {
                                s.fov_deg = f.clamp(50.0, 135.0);
                            }
                        }
                    }
                    "mouse_sens" => {
                        if let Ok(f) = v.parse::<f32>() {
                            if f.is_finite() {
                                s.mouse_sens = f.clamp(0.2, 3.0);
                            }
                        }
                    }
                    "shader_pack" => {
                        if !v.is_empty() {
                            s.shader_pack = v.to_ascii_lowercase();
                            explicit_shader_pack = true;
                        }
                    }
                    "bsl_enabled" => {
                        if !explicit_shader_pack && (v == "false" || v == "0") {
                            s.shader_pack = "vanilla".to_owned();
                        }
                    }
                    "ui_theme" => {
                        if !v.is_empty() {
                            s.ui_theme = v.to_ascii_lowercase();
                        }
                    }
                    "resource_packs" => {
                        s.selected_resource_packs = v
                            .split(',')
                            .map(|x| x.trim().to_owned())
                            .filter(|x| !x.is_empty())
                            .collect();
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
                    "video_render_distance" | "sodium_render_distance" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.render_distance = n.clamp(4, 24);
                        }
                    }
                    "video_brightness" | "sodium_brightness" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.brightness = n.min(100);
                        }
                    }
                    "video_vsync" | "sodium_vsync" => s.video.vsync = v == "true" || v == "1",
                    "video_max_fps" | "sodium_max_fps" => {
                        if let Ok(n) = v.parse::<u16>() {
                            s.video.max_fps = n;
                        }
                    }
                    "video_clouds" | "sodium_clouds" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.clouds = n.min(2);
                        }
                    }
                    "video_particles" | "sodium_particles" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.particles = n.min(2);
                        }
                    }
                    "video_show_fps" | "sodium_show_fps" => {
                        s.video.show_fps = v == "true" || v == "1"
                    }
                    "video_show_coords" | "sodium_show_coords" => {
                        s.video.show_coords = v == "true" || v == "1"
                    }
                    "video_toasts" | "sodium_toasts" => {
                        s.video.toasts_enabled = v == "true" || v == "1"
                    }
                    "video_sim_distance" | "sodium_sim_distance" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.simulation_distance = n.clamp(4, 24);
                        }
                    }
                    "video_gui_scale" | "sodium_gui_scale" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.gui_scale = n.min(4);
                        }
                    }
                    "video_fov_effects" | "sodium_fov_effects" => {
                        s.video.fov_effects = v == "true" || v == "1"
                    }
                    "video_graphics_quality" | "sodium_graphics_quality" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.graphics_quality = n.min(2);
                        }
                    }
                    "video_weather_quality" | "sodium_weather_quality" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.weather_quality = n.min(2);
                        }
                    }
                    "video_leaves_quality" | "sodium_leaves_quality" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.leaves_quality = n.min(2);
                        }
                    }
                    "video_smooth_lighting" | "sodium_smooth_lighting" => {
                        s.video.smooth_lighting = v == "true" || v == "1"
                    }
                    "video_biome_blend" | "sodium_biome_blend" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.biome_blend = n.min(7);
                        }
                    }
                    "video_mipmap_levels" | "sodium_mipmap_levels" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.mipmap_levels = n.min(4);
                        }
                    }
                    "video_chunk_threads" | "sodium_chunk_threads" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chunk_builder_threads = n.min(8);
                        }
                    }
                    "video_defer_chunks" | "sodium_defer_chunks" => {
                        s.video.defer_chunk_updates = v == "true" || v == "1"
                    }
                    "video_face_culling" | "sodium_face_culling" => {
                        s.video.use_block_face_culling = v == "true" || v == "1"
                    }
                    "video_fog_occlusion" | "sodium_fog_occlusion" => {
                        s.video.use_fog_occlusion = v == "true" || v == "1"
                    }
                    "video_entity_culling" | "sodium_entity_culling" => {
                        s.video.use_entity_culling = v == "true" || v == "1"
                    }
                    "video_anim_visible" | "sodium_anim_visible" => {
                        s.video.animate_only_visible_textures = v == "true" || v == "1"
                    }
                    "video_chunk_alloc" | "sodium_chunk_alloc" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chunk_memory_allocator = n.min(1);
                        }
                    }
                    "video_render_ahead" | "sodium_render_ahead" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.cpu_render_ahead_limit = n.min(6);
                        }
                    }
                    "video_dma" | "sodium_dma" => {
                        s.video.allow_direct_memory_access = v == "true" || v == "1"
                    }
                    "video_anim_water" | "sodium_anim_water" => {
                        s.video.anim_water = v == "true" || v == "1"
                    }
                    "video_anim_portal" | "sodium_anim_portal" => {
                        s.video.anim_portal = v == "true" || v == "1"
                    }
                    "video_anim_fire" | "sodium_anim_fire" => {
                        s.video.anim_fire = v == "true" || v == "1"
                    }
                    "video_anim_foliage" | "sodium_anim_foliage" => {
                        s.video.anim_foliage_wind = v == "true" || v == "1"
                    }
                    "video_detail_sky" | "sodium_detail_sky" => {
                        s.video.detail_sky = v == "true" || v == "1"
                    }
                    "video_detail_sun_moon" | "sodium_detail_sun_moon" => {
                        s.video.detail_sun_moon = v == "true" || v == "1"
                    }
                    "video_detail_stars" | "sodium_detail_stars" => {
                        s.video.detail_stars = v == "true" || v == "1"
                    }
                    "video_detail_biome" | "sodium_detail_biome" => {
                        s.video.detail_biome_colors = v == "true" || v == "1"
                    }
                    "video_cloud_height" | "sodium_cloud_height" => {
                        if let Ok(n) = v.parse::<u16>() {
                            s.video.cloud_height = n.clamp(64, 320);
                        }
                    }
                    "video_instant_sneak" | "sodium_instant_sneak" => {
                        s.video.instant_sneak = v == "true" || v == "1"
                    }
                    "video_panorama_speed" | "sodium_panorama_speed" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.panorama_scroll_speed = n.min(100);
                        }
                    }
                    "video_cloud_distance" | "sodium_cloud_distance" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.cloud_distance = n.clamp(16, 128);
                        }
                    }
                    "video_texture_filtering" | "sodium_texture_filtering" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.texture_filtering = n.min(2);
                        }
                    }
                    "video_weather_radius" | "sodium_weather_radius" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.weather_radius = n.clamp(3, 10);
                        }
                    }
                    "video_improved_fog" | "sodium_improved_fog" => {
                        s.video.improved_fog = v == "true" || v == "1"
                    }
                    "shader_pom_mode" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.pom_mode = n.min(2);
                        }
                    }
                    "video_debug_gui_scale" | "sodium_debug_gui_scale" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.debug_gui_scale = n.min(4);
                        }
                    }
                    "controls_quit_shortcuts" => s.video.quit_shortcuts = v == "true" || v == "1",
                    "video_chunk_fade_in" | "sodium_chunk_fade_in" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chunk_fade_in = n.min(10);
                        }
                    }
                    "video_show_vignette" | "sodium_show_vignette" => {
                        s.video.show_vignette = v == "true" || v == "1"
                    }
                    "video_improved_transparency" | "sodium_improved_transparency" => {
                        s.video.improved_transparency = v == "true" || v == "1"
                    }
                    "access_hide_sky_flashes" => s.video.hide_sky_flashes = v == "true" || v == "1",
                    "audio_music_toast" => s.video.music_toast = v == "true" || v == "1",
                    "video_menu_blur" | "sodium_menu_blur" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.menu_blur = n.min(10);
                        }
                    }
                    "access_damage_tilt" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.damage_tilt = n.min(100);
                        }
                    }
                    "access_glint_speed" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.glint_speed = n.min(100);
                        }
                    }
                    "access_glint_strength" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.glint_strength = n.min(100);
                        }
                    }
                    "access_notification_time" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.notification_time = n.clamp(5, 100);
                        }
                    }
                    "access_high_contrast" => s.video.high_contrast = v == "true" || v == "1",
                    "access_text_bg_opacity" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.text_bg_opacity = n.min(100);
                        }
                    }
                    "chat_delay_tenths" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chat_delay_tenths = n.min(60);
                        }
                    }
                    "name_tag_distance" => {
                        if let Ok(n) = v.parse::<u16>() {
                            s.video.name_tag_distance = n.min(512);
                        }
                    }
                    "access_narrator_mode" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.narrator_mode = n.min(3);
                        }
                    }
                    "game_difficulty" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.difficulty = n.min(3);
                        }
                    }
                    "game_difficulty_locked" => s.video.difficulty_locked = v == "true" || v == "1",
                    "hud_attack_indicator" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.attack_indicator = n.min(2);
                        }
                    }
                    "video_reduce_fps_afk" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.reduce_fps_afk = n.min(2);
                        }
                    }
                    "video_exclusive_fullscreen" => {
                        s.video.exclusive_fullscreen = v == "true" || v == "1"
                    }
                    "skin_layers_mask" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.skin_layers_mask = n & 0x7F;
                        }
                    }
                    "skin_main_hand_left" => s.controls.main_hand_left = v == "true" || v == "1",
                    "chat_visibility" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chat_visibility = n.min(2);
                        }
                    }
                    "chat_colors" => s.video.chat_colors = v == "true" || v == "1",
                    "chat_web_links" => s.video.chat_web_links = v == "true" || v == "1",
                    "chat_text_opacity" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chat_text_opacity = n.min(100);
                        }
                    }
                    "chat_line_spacing" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.chat_line_spacing = n.min(100);
                        }
                    }
                    "chat_command_suggestions" => {
                        s.video.command_suggestions = v == "true" || v == "1"
                    }
                    "chat_reduced_debug_info" => {
                        s.video.reduced_debug_info = v == "true" || v == "1"
                    }
                    "access_text_bg_everywhere" => {
                        s.video.text_bg_everywhere = v == "true" || v == "1"
                    }
                    "access_distortion_effects" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.distortion_effects = n.min(100);
                        }
                    }
                    "access_fov_effects" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.fov_effects_scale = n.min(100);
                        }
                    }
                    "access_darkness_pulsing" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.video.darkness_pulsing = n.min(100);
                        }
                    }
                    "access_monochrome_logo" => s.video.monochrome_logo = v == "true" || v == "1",
                    "access_hide_splash_texts" => {
                        s.video.hide_splash_texts = v == "true" || v == "1"
                    }
                    "access_rotate_with_minecart" => {
                        s.video.rotate_with_minecart = v == "true" || v == "1"
                    }
                    "controls_operator_items_tab" => {
                        let on = v == "true" || v == "1";
                        s.video.operator_items_tab = on;
                        s.controls.operator_items_tab = on;
                    }
                    "video_rain_snow" | "sodium_rain_snow" => {
                        s.video.detail_rain_snow = v == "true" || v == "1"
                    }
                    "video_underwater_fog" | "sodium_underwater_fog" => {
                        s.video.detail_underwater_fog = v == "true" || v == "1"
                    }
                    "video_anim_all" | "sodium_anim_all" => {
                        s.video.anim_all = v == "true" || v == "1"
                    }
                    "audio_master" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.master = n.min(100);
                        }
                    }
                    "audio_music" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.music = n.min(100);
                        }
                    }
                    "audio_records" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.records = n.min(100);
                        }
                    }
                    "audio_weather" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.weather = n.min(100);
                        }
                    }
                    "audio_blocks" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.blocks = n.min(100);
                        }
                    }
                    "audio_hostile" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.hostile = n.min(100);
                        }
                    }
                    "audio_neutral" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.neutral = n.min(100);
                        }
                    }
                    "audio_players" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.players = n.min(100);
                        }
                    }
                    "audio_ambient" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.ambient = n.min(100);
                        }
                    }
                    "audio_voice" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.voice = n.min(100);
                        }
                    }
                    "audio_ui_volume" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.ui_volume = n.min(100);
                        }
                    }
                    "audio_music_frequency" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.music_frequency = n.min(2);
                        }
                    }
                    "audio_directional_3d" => s.audio.directional_audio = v == "true" || v == "1",
                    "audio_subtitles" => s.audio.show_subtitles = v == "true" || v == "1",
                    "audio_device_idx" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.audio.audio_device_idx = n % 3;
                        }
                    }
                    "ctrl_sneak_toggle" => s.controls.sneak_toggle = v == "true" || v == "1",
                    "ctrl_sprint_toggle" => s.controls.sprint_toggle = v == "true" || v == "1",
                    "ctrl_auto_jump" => s.controls.auto_jump = v == "true" || v == "1",
                    "ctrl_operator_tab" => {
                        let on = v == "true" || v == "1";
                        s.controls.operator_items_tab = on;
                        s.video.operator_items_tab = on;
                    }
                    "ctrl_main_hand_left" => s.controls.main_hand_left = v == "true" || v == "1",
                    "ctrl_invert_mouse" => s.controls.invert_mouse = v == "true" || v == "1",
                    "ctrl_discrete_scroll" => {
                        s.controls.discrete_scrolling = v == "true" || v == "1"
                    }
                    "ctrl_touchscreen" => s.controls.touchscreen_mode = v == "true" || v == "1",
                    "ctrl_raw_input" => s.controls.raw_input = v == "true" || v == "1",
                    "ctrl_allow_cursor" => {
                        s.controls.allow_cursor_changes = v == "true" || v == "1"
                    }
                    "ctrl_scroll_sens" => {
                        if let Ok(n) = v.parse::<u8>() {
                            s.controls.scroll_sensitivity = n.clamp(50, 200);
                        }
                    }
                    "ctrl_gamepad_rumble" => s.controls.gamepad_rumble = v == "true" || v == "1",
                    "window_width" => {
                        if let Ok(n) = v.parse::<u32>() {
                            s.window_width = n.clamp(320, 7680);
                        }
                    }
                    "window_height" => {
                        if let Ok(n) = v.parse::<u32>() {
                            s.window_height = n.clamp(240, 4320);
                        }
                    }
                    "window_x" => {
                        if let Ok(n) = v.parse::<i32>() {
                            s.window_x = Some(n);
                        }
                    }
                    "window_y" => {
                        if let Ok(n) = v.parse::<i32>() {
                            s.window_y = Some(n);
                        }
                    }
                    "window_maximized" => s.window_maximized = v == "true" || v == "1",
                    "window_fullscreen" => s.window_fullscreen = v == "true" || v == "1",
                    "http_proxy_mode" => s.http_proxy_mode = v.to_ascii_lowercase(),
                    "http_proxy_url" => s.http_proxy_url = v.to_owned(),
                    other if other.starts_with("keybind_") => {
                        let id = match &other["keybind_".len()..] {
                            "iris_toggle" => "shader_toggle",
                            k => k,
                        };
                        if let Some(idx) = KEYBIND_DEFS.iter().position(|d| d.id == id) {
                            let val = if v == "NONE" || v.is_empty() {
                                None
                            } else {
                                Some(v.to_owned())
                            };
                            s.controls.set_bind(idx, val);
                        }
                    }
                    other if other.starts_with("shader_opt.") => {
                        let rest = &other["shader_opt.".len()..];
                        if let Some((pack_id, opt_name)) = rest.split_once('.') {
                            if let Some((ty, raw_val)) = v.split_once(':') {
                                let entry = s.shader_option_values_mut(pack_id);
                                match ty {
                                    "b" => entry
                                        .set_bool(opt_name, raw_val == "true" || raw_val == "1"),
                                    "i" => {
                                        if let Ok(iv) = raw_val.parse::<i32>() {
                                            entry.set_int(opt_name, iv);
                                        }
                                    }
                                    "f" => {
                                        if let Ok(fv) = raw_val.parse::<f32>() {
                                            if fv.is_finite() {
                                                entry.set_float(opt_name, fv);
                                            }
                                        }
                                    }
                                    "e" => entry.set_enum(opt_name, raw_val),
                                    _ => {}
                                }
                            }
                        }
                    }
                    "social_muted_players" => {
                        s.muted_players = v
                            .split(',')
                            .map(|n| n.trim())
                            .filter(|n| !n.is_empty())
                            .map(str::to_owned)
                            .collect();
                    }
                    "social_muted_uuids" => {
                        s.muted_uuids = v
                            .split(',')
                            .filter_map(|tok| decode_uuid_hex(tok.trim()))
                            .collect();
                    }
                    "asset_mirror_url" => {
                        s.asset_mirror_url = v.to_owned();
                    }
                    "custom_asset_source" => {
                        s.custom_asset_source = v.to_owned();
                    }
                    _ => {}
                }
            }
            if malformed_lines > 0 && valid_entries == 0 {
                backup_corrupted_file(
                    path,
                    &format!("no valid key=value entries ({malformed_lines} malformed lines)"),
                );
                return Self::default();
            }
            if !parsed_servers.is_empty() {
                s.servers = parsed_servers;
            }
        }
        // N46/N51/F36: Load overrides from sibling `settings.json` if present, backing up corrupted JSON.
        let json_path = path.with_file_name("settings.json");
        if json_path.exists() {
            match fs::read(&json_path) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(raw_json) if is_valid_json_object_syntax(&raw_json) => {
                        s.apply_settings_json(&raw_json);
                    }
                    Ok(_) => {
                        backup_corrupted_file(&json_path, "invalid JSON object syntax");
                    }
                    Err(e) => {
                        backup_corrupted_file(&json_path, &format!("invalid UTF-8: {e}"));
                    }
                },
                Err(e) => {
                    log::warn!(
                        "[rc-settings] failed to read '{}': {e}",
                        json_path.display()
                    );
                }
            }
        }
        s
    }

    /// Parse lightweight JSON overrides (`window`, `http_proxy`) from `settings.json`.
    pub fn apply_settings_json(&mut self, raw: &str) {
        let extract_str = |key: &str| -> Option<String> {
            let pat = format!("\"{key}\"");
            let pos = raw.find(&pat)?;
            let rest = &raw[pos + pat.len()..];
            let colon = rest.find(':')?;
            let after = rest[colon + 1..].trim_start();
            let after = after.strip_prefix('"')?;
            let mut out = String::new();
            let mut chars = after.chars();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => out.push('\n'),
                            'r' => out.push('\r'),
                            't' => out.push('\t'),
                            '"' => out.push('"'),
                            '\\' => out.push('\\'),
                            '/' => out.push('/'),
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
        };
        let extract_num = |key: &str| -> Option<i64> {
            let pat = format!("\"{key}\"");
            let pos = raw.find(&pat)?;
            let rest = &raw[pos + pat.len()..];
            let colon = rest.find(':')?;
            let after = rest[colon + 1..].trim_start();
            let end = after
                .find(|c: char| !c.is_ascii_digit() && c != '-')
                .unwrap_or(after.len());
            after[..end].parse::<i64>().ok()
        };
        let extract_bool = |key: &str| -> Option<bool> {
            let pat = format!("\"{key}\"");
            let pos = raw.find(&pat)?;
            let rest = &raw[pos + pat.len()..];
            let colon = rest.find(':')?;
            let after = rest[colon + 1..].trim_start();
            if after.starts_with("true") {
                Some(true)
            } else if after.starts_with("false") {
                Some(false)
            } else {
                None
            }
        };
        if let Some(w) = extract_num("window_width") {
            self.window_width = (w as u32).clamp(320, 7680);
        }
        if let Some(h) = extract_num("window_height") {
            self.window_height = (h as u32).clamp(240, 4320);
        }
        if let Some(x) = extract_num("window_x") {
            self.window_x = Some(x as i32);
        }
        if let Some(y) = extract_num("window_y") {
            self.window_y = Some(y as i32);
        }
        if let Some(m) = extract_bool("window_maximized") {
            self.window_maximized = m;
        }
        if let Some(f) = extract_bool("window_fullscreen") {
            self.window_fullscreen = f;
        }
        if let Some(mode) = extract_str("http_proxy_mode") {
            if !mode.is_empty() {
                self.http_proxy_mode = mode.to_ascii_lowercase();
            }
        }
        if let Some(url) = extract_str("http_proxy_url") {
            self.http_proxy_url = url;
        }
        if let Some(mirror) = extract_str("asset_mirror_url") {
            self.asset_mirror_url = mirror;
        }
        if let Some(custom_src) = extract_str("custom_asset_source") {
            self.custom_asset_source = custom_src;
        }
        if let Some(muted_csv) = extract_str("social_muted_uuids") {
            let parsed: Vec<[u8; 16]> = muted_csv
                .split(',')
                .filter_map(|tok| decode_uuid_hex(tok.trim()))
                .collect();
            if !parsed.is_empty() || muted_csv.is_empty() {
                self.muted_uuids = parsed;
            }
        }
    }

    /// N51 (v220): Convert user settings into `rc_auth::http::ProxyOverride` for system proxy detection.
    pub fn proxy_override(&self) -> rc_auth::http::ProxyOverride {
        match self.http_proxy_mode.as_str() {
            "direct" | "none" | "off" => rc_auth::http::ProxyOverride::Direct,
            "manual" if !self.http_proxy_url.trim().is_empty() => {
                rc_auth::http::ProxyOverride::Manual(self.http_proxy_url.trim().to_owned())
            }
            _ => rc_auth::http::ProxyOverride::Auto,
        }
    }

    pub fn save(&self, path: &Path) {
        let mut out = String::from("# RustCraft Client Configuration\n");
        out.push_str(&format!("fov_deg={:.1}\n", self.fov_deg));
        out.push_str(&format!("mouse_sens={:.2}\n", self.mouse_sens));
        out.push_str(&format!("shader_pack={}\n", self.shader_pack));
        out.push_str(&format!("upscaler={}\n", self.upscaler));
        out.push_str(&format!("ui_theme={}\n", self.ui_theme));
        out.push_str(&format!("language={}\n", self.language));
        out.push_str(&format!(
            "resource_packs={}\n",
            self.selected_resource_packs.join(",")
        ));
        out.push_str(&format!("bloom_enabled={}\n", self.bloom_enabled));
        out.push_str(&format!("music_enabled={}\n", self.music_enabled));
        out.push_str(&format!(
            "gpu_backend={}\n",
            self.backend_override.as_deref().unwrap_or("auto")
        ));
        out.push_str(&format!(
            "video_render_distance={}\n",
            self.video.render_distance
        ));
        out.push_str(&format!("video_brightness={}\n", self.video.brightness));
        out.push_str(&format!("video_vsync={}\n", self.video.vsync));
        out.push_str(&format!("video_max_fps={}\n", self.video.max_fps));
        out.push_str(&format!("video_clouds={}\n", self.video.clouds));
        out.push_str(&format!("video_particles={}\n", self.video.particles));
        out.push_str(&format!("video_show_fps={}\n", self.video.show_fps));
        out.push_str(&format!("video_show_coords={}\n", self.video.show_coords));
        out.push_str(&format!("video_toasts={}\n", self.video.toasts_enabled));
        out.push_str(&format!(
            "video_sim_distance={}\n",
            self.video.simulation_distance
        ));
        out.push_str(&format!("video_gui_scale={}\n", self.video.gui_scale));
        out.push_str(&format!("video_fov_effects={}\n", self.video.fov_effects));
        out.push_str(&format!(
            "video_graphics_quality={}\n",
            self.video.graphics_quality
        ));
        out.push_str(&format!(
            "video_weather_quality={}\n",
            self.video.weather_quality
        ));
        out.push_str(&format!(
            "video_leaves_quality={}\n",
            self.video.leaves_quality
        ));
        out.push_str(&format!(
            "video_smooth_lighting={}\n",
            self.video.smooth_lighting
        ));
        out.push_str(&format!("video_biome_blend={}\n", self.video.biome_blend));
        out.push_str(&format!(
            "video_mipmap_levels={}\n",
            self.video.mipmap_levels
        ));
        out.push_str(&format!(
            "video_chunk_threads={}\n",
            self.video.chunk_builder_threads
        ));
        out.push_str(&format!(
            "video_defer_chunks={}\n",
            self.video.defer_chunk_updates
        ));
        out.push_str(&format!(
            "video_face_culling={}\n",
            self.video.use_block_face_culling
        ));
        out.push_str(&format!(
            "video_fog_occlusion={}\n",
            self.video.use_fog_occlusion
        ));
        out.push_str(&format!(
            "video_entity_culling={}\n",
            self.video.use_entity_culling
        ));
        out.push_str(&format!(
            "video_anim_visible={}\n",
            self.video.animate_only_visible_textures
        ));
        out.push_str(&format!(
            "video_chunk_alloc={}\n",
            self.video.chunk_memory_allocator
        ));
        out.push_str(&format!(
            "video_render_ahead={}\n",
            self.video.cpu_render_ahead_limit
        ));
        out.push_str(&format!(
            "video_dma={}\n",
            self.video.allow_direct_memory_access
        ));
        out.push_str(&format!("video_anim_water={}\n", self.video.anim_water));
        out.push_str(&format!("video_anim_portal={}\n", self.video.anim_portal));
        out.push_str(&format!("video_anim_fire={}\n", self.video.anim_fire));
        out.push_str(&format!(
            "video_anim_foliage={}\n",
            self.video.anim_foliage_wind
        ));
        out.push_str(&format!("video_detail_sky={}\n", self.video.detail_sky));
        out.push_str(&format!(
            "video_detail_sun_moon={}\n",
            self.video.detail_sun_moon
        ));
        out.push_str(&format!("video_detail_stars={}\n", self.video.detail_stars));
        out.push_str(&format!(
            "video_detail_biome={}\n",
            self.video.detail_biome_colors
        ));
        out.push_str(&format!("video_cloud_height={}\n", self.video.cloud_height));
        out.push_str(&format!(
            "video_instant_sneak={}\n",
            self.video.instant_sneak
        ));
        out.push_str(&format!(
            "video_panorama_speed={}\n",
            self.video.panorama_scroll_speed
        ));
        out.push_str(&format!(
            "video_cloud_distance={}\n",
            self.video.cloud_distance
        ));
        out.push_str(&format!(
            "video_texture_filtering={}\n",
            self.video.texture_filtering
        ));
        out.push_str(&format!(
            "video_weather_radius={}\n",
            self.video.weather_radius
        ));
        out.push_str(&format!("video_improved_fog={}\n", self.video.improved_fog));
        out.push_str(&format!("shader_pom_mode={}\n", self.video.pom_mode));
        out.push_str(&format!(
            "video_debug_gui_scale={}\n",
            self.video.debug_gui_scale
        ));
        out.push_str(&format!(
            "controls_quit_shortcuts={}\n",
            self.video.quit_shortcuts
        ));
        out.push_str(&format!(
            "video_chunk_fade_in={}\n",
            self.video.chunk_fade_in
        ));
        out.push_str(&format!(
            "video_show_vignette={}\n",
            self.video.show_vignette
        ));
        out.push_str(&format!(
            "video_improved_transparency={}\n",
            self.video.improved_transparency
        ));
        out.push_str(&format!(
            "access_hide_sky_flashes={}\n",
            self.video.hide_sky_flashes
        ));
        out.push_str(&format!("audio_music_toast={}\n", self.video.music_toast));
        out.push_str(&format!("video_menu_blur={}\n", self.video.menu_blur));
        out.push_str(&format!("access_damage_tilt={}\n", self.video.damage_tilt));
        out.push_str(&format!("access_glint_speed={}\n", self.video.glint_speed));
        out.push_str(&format!(
            "access_glint_strength={}\n",
            self.video.glint_strength
        ));
        out.push_str(&format!(
            "access_notification_time={}\n",
            self.video.notification_time
        ));
        out.push_str(&format!(
            "access_high_contrast={}\n",
            self.video.high_contrast
        ));
        out.push_str(&format!(
            "access_text_bg_opacity={}\n",
            self.video.text_bg_opacity
        ));
        out.push_str(&format!(
            "chat_delay_tenths={}\n",
            self.video.chat_delay_tenths
        ));
        out.push_str(&format!(
            "name_tag_distance={}\n",
            self.video.name_tag_distance
        ));
        out.push_str(&format!(
            "access_narrator_mode={}\n",
            self.video.narrator_mode
        ));
        out.push_str(&format!("game_difficulty={}\n", self.video.difficulty));
        out.push_str(&format!(
            "game_difficulty_locked={}\n",
            self.video.difficulty_locked
        ));
        out.push_str(&format!(
            "hud_attack_indicator={}\n",
            self.video.attack_indicator
        ));
        out.push_str(&format!(
            "video_reduce_fps_afk={}\n",
            self.video.reduce_fps_afk
        ));
        out.push_str(&format!(
            "video_exclusive_fullscreen={}\n",
            self.video.exclusive_fullscreen
        ));
        out.push_str(&format!(
            "skin_layers_mask={}\n",
            self.video.skin_layers_mask
        ));
        out.push_str(&format!("chat_visibility={}\n", self.video.chat_visibility));
        out.push_str(&format!("chat_colors={}\n", self.video.chat_colors));
        out.push_str(&format!("chat_web_links={}\n", self.video.chat_web_links));
        out.push_str(&format!(
            "chat_text_opacity={}\n",
            self.video.chat_text_opacity
        ));
        out.push_str(&format!(
            "chat_line_spacing={}\n",
            self.video.chat_line_spacing
        ));
        out.push_str(&format!(
            "chat_command_suggestions={}\n",
            self.video.command_suggestions
        ));
        out.push_str(&format!(
            "chat_reduced_debug_info={}\n",
            self.video.reduced_debug_info
        ));
        out.push_str(&format!(
            "access_text_bg_everywhere={}\n",
            self.video.text_bg_everywhere
        ));
        out.push_str(&format!(
            "access_distortion_effects={}\n",
            self.video.distortion_effects
        ));
        out.push_str(&format!(
            "access_fov_effects={}\n",
            self.video.fov_effects_scale
        ));
        out.push_str(&format!(
            "access_darkness_pulsing={}\n",
            self.video.darkness_pulsing
        ));
        out.push_str(&format!(
            "access_monochrome_logo={}\n",
            self.video.monochrome_logo
        ));
        out.push_str(&format!(
            "access_hide_splash_texts={}\n",
            self.video.hide_splash_texts
        ));
        out.push_str(&format!(
            "access_rotate_with_minecart={}\n",
            self.video.rotate_with_minecart
        ));
        out.push_str(&format!(
            "controls_operator_items_tab={}\n",
            self.video.operator_items_tab
        ));
        out.push_str(&format!(
            "video_rain_snow={}\n",
            self.video.detail_rain_snow
        ));
        out.push_str(&format!(
            "video_underwater_fog={}\n",
            self.video.detail_underwater_fog
        ));
        out.push_str(&format!("video_anim_all={}\n", self.video.anim_all));
        out.push_str(&format!("audio_master={}\n", self.audio.master));
        out.push_str(&format!("audio_music={}\n", self.audio.music));
        out.push_str(&format!("audio_records={}\n", self.audio.records));
        out.push_str(&format!("audio_weather={}\n", self.audio.weather));
        out.push_str(&format!("audio_blocks={}\n", self.audio.blocks));
        out.push_str(&format!("audio_hostile={}\n", self.audio.hostile));
        out.push_str(&format!("audio_neutral={}\n", self.audio.neutral));
        out.push_str(&format!("audio_players={}\n", self.audio.players));
        out.push_str(&format!("audio_ambient={}\n", self.audio.ambient));
        out.push_str(&format!("audio_voice={}\n", self.audio.voice));
        out.push_str(&format!("audio_ui_volume={}\n", self.audio.ui_volume));
        out.push_str(&format!(
            "audio_music_frequency={}\n",
            self.audio.music_frequency
        ));
        out.push_str(&format!(
            "audio_directional_3d={}\n",
            self.audio.directional_audio
        ));
        out.push_str(&format!("audio_subtitles={}\n", self.audio.show_subtitles));
        out.push_str(&format!(
            "audio_device_idx={}\n",
            self.audio.audio_device_idx
        ));
        out.push_str(&format!(
            "ctrl_sneak_toggle={}\n",
            self.controls.sneak_toggle
        ));
        out.push_str(&format!(
            "ctrl_sprint_toggle={}\n",
            self.controls.sprint_toggle
        ));
        out.push_str(&format!("ctrl_auto_jump={}\n", self.controls.auto_jump));
        out.push_str(&format!(
            "ctrl_operator_tab={}\n",
            self.controls.operator_items_tab
        ));
        out.push_str(&format!(
            "ctrl_main_hand_left={}\n",
            self.controls.main_hand_left
        ));
        out.push_str(&format!(
            "ctrl_invert_mouse={}\n",
            self.controls.invert_mouse
        ));
        out.push_str(&format!(
            "ctrl_discrete_scroll={}\n",
            self.controls.discrete_scrolling
        ));
        out.push_str(&format!(
            "ctrl_touchscreen={}\n",
            self.controls.touchscreen_mode
        ));
        out.push_str(&format!("ctrl_raw_input={}\n", self.controls.raw_input));
        out.push_str(&format!(
            "ctrl_allow_cursor={}\n",
            self.controls.allow_cursor_changes
        ));
        out.push_str(&format!(
            "ctrl_scroll_sens={}\n",
            self.controls.scroll_sensitivity
        ));
        out.push_str(&format!(
            "ctrl_gamepad_rumble={}\n",
            self.controls.gamepad_rumble
        ));
        out.push_str(&format!("window_width={}\n", self.window_width));
        out.push_str(&format!("window_height={}\n", self.window_height));
        if let Some(wx) = self.window_x {
            out.push_str(&format!("window_x={wx}\n"));
        }
        if let Some(wy) = self.window_y {
            out.push_str(&format!("window_y={wy}\n"));
        }
        out.push_str(&format!("window_maximized={}\n", self.window_maximized));
        out.push_str(&format!("window_fullscreen={}\n", self.window_fullscreen));
        out.push_str(&format!("http_proxy_mode={}\n", self.http_proxy_mode));
        out.push_str(&format!("http_proxy_url={}\n", self.http_proxy_url));
        let mut sorted_muted = self.muted_players.clone();
        sorted_muted.sort_by_key(|n| n.to_ascii_lowercase());
        sorted_muted.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let clean_muted: Vec<String> = sorted_muted
            .into_iter()
            .map(|n| n.replace([',', '\r', '\n'], "").trim().to_owned())
            .filter(|n| !n.is_empty())
            .collect();
        out.push_str(&format!("social_muted_players={}\n", clean_muted.join(",")));
        let mut sorted_uuids = self.muted_uuids.clone();
        sorted_uuids.sort_unstable();
        sorted_uuids.dedup();
        let encoded_uuids: Vec<String> = sorted_uuids.iter().map(encode_uuid_hex).collect();
        out.push_str(&format!("social_muted_uuids={}\n", encoded_uuids.join(",")));
        out.push_str(&format!(
            "asset_mirror_url={}\n",
            self.asset_mirror_url.replace(['\r', '\n'], "").trim()
        ));
        out.push_str(&format!(
            "custom_asset_source={}\n",
            self.custom_asset_source.replace(['\r', '\n'], "").trim()
        ));
        for (i, def) in KEYBIND_DEFS.iter().enumerate() {
            let val = self.controls.bind_of(i).unwrap_or("NONE");
            out.push_str(&format!("keybind_{}={}\n", def.id, val));
        }
        let clean = |v: &str| v.replace(['|', '\r', '\n'], "");
        for srv in &self.servers {
            out.push_str(&format!(
                "server={}|{}|{}|{}\n",
                clean(&srv.name),
                clean(&srv.address),
                clean(&srv.username),
                srv.edition.id()
            ));
        }
        for (pack_id, vals) in &self.shader_options {
            for (opt_name, val) in &vals.overrides {
                let encoded = match val {
                    ShaderOptionValue::Bool(b) => format!("b:{b}"),
                    ShaderOptionValue::Int(i) => format!("i:{i}"),
                    ShaderOptionValue::Float(f) => format!("f:{f:.4}"),
                    ShaderOptionValue::Enum(e) => format!("e:{}", clean(e)),
                };
                out.push_str(&format!("shader_opt.{pack_id}.{opt_name}={encoded}\n"));
            }
        }
        if let Err(e) = write_atomic_file(path, "rustcraft.cfg", &out) {
            log::warn!(
                "[rc-settings] atomic save failed for '{}': {e}",
                path.display()
            );
        }

        // Also mirror shader pack & option overrides to `settings.json` for external tooling interoperability
        let json_path = path.with_file_name("settings.json");
        let esc = |t: &str| t.replace('\\', "\\\\").replace('"', "\\\"");
        let mut js = String::from("{\n");
        js.push_str(&format!(
            "  \"shader_pack\": \"{}\",\n",
            esc(&self.shader_pack)
        ));
        js.push_str(&format!("  \"window_width\": {},\n", self.window_width));
        js.push_str(&format!("  \"window_height\": {},\n", self.window_height));
        if let Some(wx) = self.window_x {
            js.push_str(&format!("  \"window_x\": {wx},\n"));
        }
        if let Some(wy) = self.window_y {
            js.push_str(&format!("  \"window_y\": {wy},\n"));
        }
        js.push_str(&format!(
            "  \"window_maximized\": {},\n",
            self.window_maximized
        ));
        js.push_str(&format!(
            "  \"window_fullscreen\": {},\n",
            self.window_fullscreen
        ));
        js.push_str(&format!(
            "  \"http_proxy_mode\": \"{}\",\n",
            esc(&self.http_proxy_mode)
        ));
        js.push_str(&format!(
            "  \"http_proxy_url\": \"{}\",\n",
            esc(&self.http_proxy_url)
        ));
        js.push_str(&format!(
            "  \"asset_mirror_url\": \"{}\",\n",
            esc(self.asset_mirror_url.trim())
        ));
        js.push_str(&format!(
            "  \"custom_asset_source\": \"{}\",\n",
            esc(self.custom_asset_source.trim())
        ));
        js.push_str(&format!(
            "  \"social_muted_uuids\": \"{}\",\n",
            esc(&encoded_uuids.join(","))
        ));
        js.push_str("  \"shader_options\": {\n");
        let pack_count = self.shader_options.len();
        for (pi, (pack_id, vals)) in self.shader_options.iter().enumerate() {
            js.push_str(&format!("    \"{}\": {{\n", esc(pack_id)));
            let opt_count = vals.overrides.len();
            for (oi, (opt_name, val)) in vals.overrides.iter().enumerate() {
                let v_str = match val {
                    ShaderOptionValue::Bool(b) => {
                        if *b {
                            "true".to_owned()
                        } else {
                            "false".to_owned()
                        }
                    }
                    ShaderOptionValue::Int(i) => format!("{i}"),
                    ShaderOptionValue::Float(f) => format!("{f:.4}"),
                    ShaderOptionValue::Enum(e) => format!("\"{}\"", esc(e)),
                };
                let comma = if oi + 1 < opt_count { "," } else { "" };
                js.push_str(&format!("      \"{}\": {v_str}{comma}\n", esc(opt_name)));
            }
            let p_comma = if pi + 1 < pack_count { "," } else { "" };
            js.push_str(&format!("    }}{p_comma}\n"));
        }
        js.push_str("  }\n}\n");
        if let Err(e) = write_atomic_file(&json_path, "settings.json", &js) {
            log::warn!(
                "[rc-settings] atomic save failed for '{}': {e}",
                json_path.display()
            );
        }
    }
}

#[cfg(test)]
mod rotating_corrupted_backup_tests {
    use super::{ClientSettings, MAX_CORRUPTED_BACKUPS, list_corrupted_backups};

    #[test]
    fn seven_consecutive_corruptions_keep_only_latest_five_distinct_backups() {
        let dir =
            std::env::temp_dir().join(format!("rustcraft_d1_rotating_bak_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("rustcraft.cfg");

        for i in 1..=7u32 {
            // Write distinct invalid UTF-8 payload with marker byte so we can verify no overwrite
            let mut payload = vec![0xFFu8, 0xFEu8, 0x00u8];
            payload.extend_from_slice(format!("corrupt_gen_{i}").as_bytes());
            std::fs::write(&cfg_path, &payload).unwrap();
            let _ = ClientSettings::load(&cfg_path);
        }

        let backups = list_corrupted_backups(&cfg_path);
        assert_eq!(backups.len(), MAX_CORRUPTED_BACKUPS);
        // Verify the 5 retained backups correspond to generations 3..=7 in order
        for (idx, bak) in backups.iter().enumerate() {
            let bytes = std::fs::read(bak).unwrap();
            let expected = format!("corrupt_gen_{}", idx + 3);
            assert!(
                bytes
                    .windows(expected.len())
                    .any(|w| w == expected.as_bytes()),
                "backup {} should contain {}",
                bak.display(),
                expected
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
