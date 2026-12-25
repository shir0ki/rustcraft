//! Pure-Vanilla client subsystems:
//! - `TeamRegistry` (`SetPlayerTeam 0x65` colored prefixes/suffixes for Tab list & Nametags)
//! - `WorldBorderState` (`InitializeBorder 0x25` / `SetBorderSize 0x51` 3D wall + red warning vignette)
//! - `FrameTimeGraph` (Java `F3 + 2` 120-frame bar chart)
//! - `KeybindConfig` (Vanilla Controls keybind persistence)
//! - `SoundMixerConfig` (Vanilla multi-category volume sliders + 3D distance attenuation)

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_left, push_rect};

// ─────────────────────────── 1. Vanilla Teams (0x65) ───────────────────────────

#[derive(Clone, Debug)]
pub struct VanillaTeam {
    pub prefix: String,
    pub suffix: String,
    pub color: i32,
}

#[derive(Default, Debug)]
pub struct TeamRegistry {
    teams: HashMap<String, VanillaTeam>,
    member_to_team: HashMap<String, String>,
}

impl TeamRegistry {
    pub fn apply(
        &mut self,
        name: String,
        mode: u8,
        prefix: String,
        suffix: String,
        color: i32,
        entities: Vec<String>,
    ) {
        match mode {
            0 => {
                // Create team
                self.teams.insert(
                    name.clone(),
                    VanillaTeam {
                        prefix,
                        suffix,
                        color,
                    },
                );
                for e in entities {
                    self.member_to_team.insert(e, name.clone());
                }
            }
            1 => {
                // Remove team
                self.teams.remove(&name);
                self.member_to_team.retain(|_, t| t != &name);
            }
            2 => {
                // Update team metadata
                if let Some(t) = self.teams.get_mut(&name) {
                    t.prefix = prefix;
                    t.suffix = suffix;
                    t.color = color;
                }
            }
            3 => {
                // Add entities to team
                for e in entities {
                    self.member_to_team.insert(e, name.clone());
                }
            }
            4 => {
                // Remove entities from team
                for e in entities {
                    if self
                        .member_to_team
                        .get(&e)
                        .map(|t| t == &name)
                        .unwrap_or(false)
                    {
                        self.member_to_team.remove(&e);
                    }
                }
            }
            _ => {}
        }
    }

    /// Format a player's display name with their Vanilla team color code, prefix, and suffix.
    #[allow(dead_code)]
    pub fn format_name(&self, raw_name: &str) -> String {
        let Some(team_name) = self.member_to_team.get(raw_name) else {
            return raw_name.to_owned();
        };
        let Some(team) = self.teams.get(team_name) else {
            return raw_name.to_owned();
        };
        let code = match team.color {
            0..=9 => char::from(b'0' + team.color as u8),
            10..=15 => char::from(b'a' + (team.color - 10) as u8),
            _ => 'f',
        };
        format!("§{code}{}{raw_name}{}§r", team.prefix, team.suffix)
    }

    /// Map a Vanilla Minecraft scoreboard team formatting color index (`0..=15`) to sRGB `[r, g, b]`.
    #[inline]
    pub fn formatting_color_rgb(color: i32) -> Option<[f32; 3]> {
        match color {
            0 => Some([0.0, 0.0, 0.0]),                     // Black (#000000)
            1 => Some([0.0, 0.0, 170.0 / 255.0]),           // Dark Blue (#0000AA)
            2 => Some([0.0, 170.0 / 255.0, 0.0]),           // Dark Green (#00AA00)
            3 => Some([0.0, 170.0 / 255.0, 170.0 / 255.0]), // Dark Aqua (#00AAAA)
            4 => Some([170.0 / 255.0, 0.0, 0.0]),           // Dark Red (#AA0000)
            5 => Some([170.0 / 255.0, 0.0, 170.0 / 255.0]), // Dark Purple (#AA00AA)
            6 => Some([1.0, 170.0 / 255.0, 0.0]),           // Gold (#FFAA00)
            7 => Some([170.0 / 255.0, 170.0 / 255.0, 170.0 / 255.0]), // Gray (#AAAAAA)
            8 => Some([85.0 / 255.0, 85.0 / 255.0, 85.0 / 255.0]), // Dark Gray (#555555)
            9 => Some([85.0 / 255.0, 85.0 / 255.0, 1.0]),   // Blue (#5555FF)
            10 => Some([85.0 / 255.0, 1.0, 85.0 / 255.0]),  // Green (#55FF55)
            11 => Some([85.0 / 255.0, 1.0, 1.0]),           // Aqua (#55FFFF)
            12 => Some([1.0, 85.0 / 255.0, 85.0 / 255.0]),  // Red (#FF5555)
            13 => Some([1.0, 85.0 / 255.0, 1.0]),           // Light Purple (#FF55FF)
            14 => Some([1.0, 1.0, 85.0 / 255.0]),           // Yellow (#FFFF55)
            15 => Some([1.0, 1.0, 1.0]),                    // White (#FFFFFF)
            _ => None,
        }
    }

    /// Look up the sRGB team color for a scoreboard member entry (player username or hyphenated entity UUID).
    pub fn team_color_rgb(&self, member: &str) -> Option<[f32; 3]> {
        let team_name = self.member_to_team.get(member)?;
        let team = self.teams.get(team_name)?;
        Self::formatting_color_rgb(team.color)
    }

    /// Resolve an entity's glowing outline sRGB color (`0x40` Spectral/Glowing effect):
    /// checks player username first, then hyphenated lowercase entity UUID, defaulting to Vanilla white.
    pub fn resolve_entity_glow_color(&self, player_name: Option<&str>, uuid: [u8; 16]) -> [f32; 3] {
        if let Some(name) = player_name {
            if let Some(rgb) = self.team_color_rgb(name) {
                return rgb;
            }
        }
        if uuid != [0u8; 16] {
            let uuid_str = format!(
                "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                uuid[0],
                uuid[1],
                uuid[2],
                uuid[3],
                uuid[4],
                uuid[5],
                uuid[6],
                uuid[7],
                uuid[8],
                uuid[9],
                uuid[10],
                uuid[11],
                uuid[12],
                uuid[13],
                uuid[14],
                uuid[15],
            );
            if let Some(rgb) = self.team_color_rgb(&uuid_str) {
                return rgb;
            }
        }
        [1.0, 1.0, 1.0]
    }
}

// ─────────────────────────── 2. World Border (0x25 / 0x51) ───────────────────────────

#[derive(Clone, Debug)]
pub struct WorldBorderState {
    pub center_x: f64,
    pub center_z: f64,
    pub diameter: f64,
    pub target_diameter: f64,
    pub lerp_start_diameter: f64,
    pub lerp_elapsed: f64,
    pub lerp_duration_secs: f64,
    pub warning_blocks: f64,
    pub active: bool,
}

impl Default for WorldBorderState {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            diameter: 59_999_968.0,
            target_diameter: 59_999_968.0,
            lerp_start_diameter: 59_999_968.0,
            lerp_elapsed: 0.0,
            lerp_duration_secs: 0.0,
            warning_blocks: 5.0,
            active: false,
        }
    }
}

impl WorldBorderState {
    pub fn init(
        &mut self,
        x: f64,
        z: f64,
        old_d: f64,
        new_d: f64,
        speed_ms: i64,
        warning_blocks: i32,
    ) {
        self.center_x = x;
        self.center_z = z;
        self.warning_blocks = warning_blocks.max(1) as f64;
        self.lerp_size(old_d, new_d, speed_ms);
    }

    pub fn set_center(&mut self, x: f64, z: f64) {
        self.center_x = x;
        self.center_z = z;
    }

    pub fn set_size(&mut self, d: f64) {
        let clamped = d.max(1.0);
        self.diameter = clamped;
        self.target_diameter = clamped;
        self.lerp_start_diameter = clamped;
        self.lerp_elapsed = 0.0;
        self.lerp_duration_secs = 0.0;
        self.active = clamped < 50_000_000.0;
    }

    pub fn lerp_size(&mut self, old_d: f64, new_d: f64, speed_ms: i64) {
        let start = old_d.max(1.0);
        let end = new_d.max(1.0);
        self.lerp_start_diameter = start;
        self.target_diameter = end;
        self.lerp_elapsed = 0.0;
        if speed_ms > 0 && (start - end).abs() > 0.001 {
            self.diameter = start;
            self.lerp_duration_secs = (speed_ms as f64) / 1000.0;
        } else {
            self.diameter = end;
            self.lerp_duration_secs = 0.0;
        }
        self.active = start < 50_000_000.0 || end < 50_000_000.0;
    }

    /// W45: Vanilla world border wall color:
    /// - Shrinking: warning red `#FF3030`
    /// - Expanding: emerald green `#40FF80`
    /// - Stable: cyan-blue `#20A0FF`
    pub fn wall_color_rgb(&self) -> [f32; 3] {
        let delta = self.target_diameter - self.diameter;
        if delta < -0.05 {
            [1.0, 0.188, 0.188]
        } else if delta > 0.05 {
            [0.251, 1.0, 0.502]
        } else {
            [0.125, 0.627, 1.0]
        }
    }

    pub fn step(&mut self, dt: f32) {
        if self.lerp_duration_secs > 0.0 {
            self.lerp_elapsed += dt.max(0.0) as f64;
            let t = (self.lerp_elapsed / self.lerp_duration_secs).clamp(0.0, 1.0);
            self.diameter =
                self.lerp_start_diameter + (self.target_diameter - self.lerp_start_diameter) * t;
            if t >= 1.0 {
                self.diameter = self.target_diameter;
                self.lerp_duration_secs = 0.0;
                self.active = self.target_diameter < 50_000_000.0;
            }
        } else if (self.diameter - self.target_diameter).abs() > 0.01 {
            let alpha = (dt as f64 * 0.5).clamp(0.0, 1.0);
            self.diameter += (self.target_diameter - self.diameter) * alpha;
        }
    }

    /// Distance from `(px, pz)` to the nearest world border edge (negative if outside).
    pub fn distance_to_edge(&self, px: f64, pz: f64) -> f64 {
        let half = self.diameter * 0.5;
        let dx = half - (px - self.center_x).abs();
        let dz = half - (pz - self.center_z).abs();
        dx.min(dz)
    }

    /// Vanilla red vignette intensity `0.0..=1.0` as the player nears the world border.
    pub fn warning_intensity(&self, px: f64, pz: f64) -> f32 {
        if !self.active {
            return 0.0;
        }
        let dist = self.distance_to_edge(px, pz);
        if dist >= self.warning_blocks {
            0.0
        } else {
            ((self.warning_blocks - dist) / self.warning_blocks).clamp(0.0, 1.0) as f32
        }
    }

    /// Append 3D vertical wall wireframe segments for nearby world border edges.
    pub fn append_border_lines(&self, out: &mut Vec<[f32; 3]>, player_pos: [f32; 3]) {
        if !self.active {
            return;
        }
        let half = (self.diameter * 0.5) as f32;
        let cx = self.center_x as f32;
        let cz = self.center_z as f32;
        let min_x = cx - half;
        let max_x = cx + half;
        let min_z = cz - half;
        let max_z = cz + half;
        let y0 = (player_pos[1] - 32.0).max(-64.0);
        let y1 = (player_pos[1] + 48.0).min(320.0);
        let span = 48.0f32;

        // Draw vertical pillars every 4 blocks along any border edge within 64 blocks of the player
        let mut draw_x_wall = |wx: f32| {
            if (player_pos[0] - wx).abs() < 64.0 {
                let z_start = (player_pos[2] - span).max(min_z);
                let z_end = (player_pos[2] + span).min(max_z);
                let mut z = (z_start / 4.0).floor() * 4.0;
                while z <= z_end {
                    out.push([wx, y0, z]);
                    out.push([wx, y1, z]);
                    z += 4.0;
                }
                let mut y = (y0 / 4.0).floor() * 4.0;
                while y <= y1 {
                    out.push([wx, y, z_start]);
                    out.push([wx, y, z_end]);
                    y += 4.0;
                }
            }
        };
        draw_x_wall(min_x);
        draw_x_wall(max_x);

        let mut draw_z_wall = |wz: f32| {
            if (player_pos[2] - wz).abs() < 64.0 {
                let x_start = (player_pos[0] - span).max(min_x);
                let x_end = (player_pos[0] + span).min(max_x);
                let mut x = (x_start / 4.0).floor() * 4.0;
                while x <= x_end {
                    out.push([x, y0, wz]);
                    out.push([x, y1, wz]);
                    x += 4.0;
                }
                let mut y = (y0 / 4.0).floor() * 4.0;
                while y <= y1 {
                    out.push([x_start, y, wz]);
                    out.push([x_end, y, wz]);
                    y += 4.0;
                }
            }
        };
        draw_z_wall(min_z);
        draw_z_wall(max_z);
    }
}

// ─────────────────────────── 3. Java F3+2 Frame-Time Graph ───────────────────────────

pub struct FrameTimeGraph {
    samples_ms: VecDeque<f32>,
    net_ping_ms: VecDeque<f32>,
    pub world_ms: f32,
    pub mesh_ms: f32,
    pub sim_ms: f32,
    pub ui_ms: f32,
    pub visible: bool,
    /// 1.20.2 `F3 + 1` Profiler / Frame Breakdown Chart
    pub show_pie: bool,
    /// 1.20.2 `F3 + 3` Network Ping & Bandwidth Chart
    pub show_net: bool,
}

impl Default for FrameTimeGraph {
    fn default() -> Self {
        Self {
            samples_ms: VecDeque::with_capacity(128),
            net_ping_ms: VecDeque::with_capacity(128),
            world_ms: 0.0,
            mesh_ms: 0.0,
            sim_ms: 0.0,
            ui_ms: 0.0,
            visible: false,
            show_pie: false,
            show_net: false,
        }
    }
}

impl FrameTimeGraph {
    pub fn push_dt(&mut self, dt_secs: f32) {
        let ms = (dt_secs * 1000.0).clamp(0.1, 100.0);
        if self.samples_ms.len() >= 120 {
            self.samples_ms.pop_front();
        }
        self.samples_ms.push_back(ms);
    }

    pub fn push_breakdown(&mut self, world_ms: f32, mesh_ms: f32, sim_ms: f32, ui_ms: f32) {
        self.world_ms = world_ms.max(0.0);
        self.mesh_ms = mesh_ms.max(0.0);
        self.sim_ms = sim_ms.max(0.0);
        self.ui_ms = ui_ms.max(0.0);
    }

    pub fn push_ping(&mut self, ping_ms: f32) {
        let clamped = ping_ms.clamp(0.0, 500.0);
        if self.net_ping_ms.len() >= 120 {
            self.net_ping_ms.pop_front();
        }
        self.net_ping_ms.push_back(clamped);
    }

    /// Render Vanilla Java 1.20.2+ debug charts: `F3+2` FPS/Frame-time, `F3+1` Profiler Breakdown, `F3+3` Net Ping.
    pub fn append_hud(&self, out: &mut Vec<HudVertex>, aspect: f32) {
        let safe_aspect = aspect.max(0.5);
        // F3+2: Bottom-left FPS & frame-time bar chart
        if self.visible && !self.samples_ms.is_empty() {
            let x0 = -0.97;
            let y0 = -0.97;
            let w = 0.62;
            let h = 0.24;
            push_rect(out, x0, y0, x0 + w, y0 + h, [0.05, 0.06, 0.09, 0.72]);
            let line_60_y = y0 + (16.67 / 50.0) * h;
            push_rect(
                out,
                x0,
                line_60_y,
                x0 + w,
                line_60_y + 0.003,
                [0.45, 0.90, 0.45, 0.65],
            );

            let bar_w = w / 120.0;
            let mut sum = 0.0f32;
            for (i, &ms) in self.samples_ms.iter().enumerate() {
                sum += ms;
                let frac = (ms / 50.0).clamp(0.02, 1.0);
                let col = if ms <= 16.7 {
                    [0.24, 0.88, 0.34, 0.92]
                } else if ms <= 33.3 {
                    [0.95, 0.82, 0.20, 0.92]
                } else {
                    [0.92, 0.22, 0.20, 0.95]
                };
                let bx0 = x0 + i as f32 * bar_w;
                push_rect(out, bx0, y0, bx0 + bar_w * 0.92, y0 + frac * h, col);
            }
            let avg = sum / self.samples_ms.len() as f32;
            draw_text_left(
                out,
                &format!("F3+2 AVG {avg:.1}MS ({:.0} FPS)", 1000.0 / avg.max(0.1)),
                x0 + 0.01,
                y0 + h + 0.018,
                0.0040,
                safe_aspect,
                [0.92, 0.96, 0.98, 0.96],
            );
        }

        // F3+1: Bottom-right Profiler Breakdown chart (1.20.2+)
        if self.show_pie {
            let w = 0.56;
            let h = 0.22;
            let x0 = 0.97 - w;
            let y0 = if self.show_net { -0.69 } else { -0.97 };
            push_rect(out, x0, y0, x0 + w, y0 + h, [0.05, 0.06, 0.09, 0.78]);
            draw_text_left(
                out,
                "F3+1 PROFILER [root.tick]",
                x0 + 0.012,
                y0 + h - 0.026,
                0.0038,
                safe_aspect,
                [0.95, 0.97, 1.0, 0.96],
            );
            let total_ms = self.world_ms + self.mesh_ms + self.sim_ms + self.ui_ms;
            let (fw, fm, fs, fu) = if total_ms > 0.001 {
                (
                    self.world_ms / total_ms,
                    self.mesh_ms / total_ms,
                    self.sim_ms / total_ms,
                    self.ui_ms / total_ms,
                )
            } else {
                (0.54, 0.22, 0.14, 0.10)
            };
            let slices: [(&str, f32, [f32; 4]); 4] = [
                ("WORLD RENDER", fw, [0.28, 0.78, 0.42, 0.92]),
                ("CHUNK MESH", fm, [0.30, 0.62, 0.95, 0.92]),
                ("ENTITIES/AI", fs, [0.95, 0.72, 0.22, 0.92]),
                ("HUD & UI", fu, [0.85, 0.36, 0.78, 0.92]),
            ];
            let bar_x0 = x0 + 0.014;
            let bar_w = w - 0.028;
            let bar_y0 = y0 + h - 0.072;
            let mut cx = bar_x0;
            for &(_, frac, col) in &slices {
                let sw = bar_w * frac;
                push_rect(out, cx, bar_y0, cx + sw, bar_y0 + 0.024, col);
                cx += sw;
            }
            for (idx, &(label, frac, col)) in slices.iter().enumerate() {
                let ly = bar_y0 - 0.026 - idx as f32 * 0.028;
                push_rect(out, bar_x0, ly - 0.008, bar_x0 + 0.016, ly + 0.008, col);
                draw_text_left(
                    out,
                    &format!("{label} {:.0}%", frac * 100.0),
                    bar_x0 + 0.026,
                    ly,
                    0.0034,
                    safe_aspect,
                    [0.90, 0.93, 0.96, 0.94],
                );
            }
        }

        // F3+3: Bottom-right Network Ping & Bandwidth chart (1.20.2+)
        if self.show_net {
            let w = 0.56;
            let h = 0.22;
            let x0 = 0.97 - w;
            let y0 = -0.97;
            push_rect(out, x0, y0, x0 + w, y0 + h, [0.05, 0.06, 0.09, 0.76]);
            let bar_w = w / 120.0;
            let mut sum = 0.0f32;
            let count = self.net_ping_ms.len().max(1);
            for (i, &pms) in self.net_ping_ms.iter().enumerate() {
                sum += pms;
                let frac = (pms / 250.0).clamp(0.03, 1.0);
                let col = if pms <= 60.0 {
                    [0.24, 0.85, 0.92, 0.92]
                } else if pms <= 150.0 {
                    [0.95, 0.80, 0.24, 0.92]
                } else {
                    [0.94, 0.26, 0.24, 0.95]
                };
                let bx0 = x0 + i as f32 * bar_w;
                push_rect(out, bx0, y0, bx0 + bar_w * 0.92, y0 + frac * h, col);
            }
            let avg_ping = if self.net_ping_ms.is_empty() {
                0.0
            } else {
                sum / count as f32
            };
            draw_text_left(
                out,
                &format!("F3+3 PING {avg_ping:.0}MS (NET)"),
                x0 + 0.01,
                y0 + h + 0.018,
                0.0040,
                safe_aspect,
                [0.72, 0.95, 1.0, 0.96],
            );
        }
    }
}

// ─────────────────────────── 4. Vanilla Keybinds & Sound Mixer ───────────────────────────

#[derive(Clone, Debug)]
pub struct KeybindConfig {
    pub forward: String,
    pub back: String,
    pub left: String,
    pub right: String,
    pub jump: String,
    pub sneak: String,
    pub sprint: String,
    pub inventory: String,
    pub drop: String,
    pub swap_offhand: String,
    pub chat: String,
    pub perspective: String,
    pub screenshot: String,
    pub hide_hud: String,
}

impl Default for KeybindConfig {
    fn default() -> Self {
        Self {
            forward: "KeyW".to_owned(),
            back: "KeyS".to_owned(),
            left: "KeyA".to_owned(),
            right: "KeyD".to_owned(),
            jump: "Space".to_owned(),
            sneak: "ShiftLeft".to_owned(),
            sprint: "ControlLeft".to_owned(),
            inventory: "KeyE".to_owned(),
            drop: "KeyQ".to_owned(),
            swap_offhand: "KeyF".to_owned(),
            chat: "KeyT".to_owned(),
            perspective: "F5".to_owned(),
            screenshot: "F2".to_owned(),
            hide_hud: "F1".to_owned(),
        }
    }
}

impl KeybindConfig {
    pub fn load(path: &Path) -> Self {
        let mut cfg = Self::default();
        let Ok(raw) = std::fs::read_to_string(path) else {
            return cfg;
        };
        for line in raw.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let val = v.trim().to_owned();
            if val.is_empty() {
                continue;
            }
            match k.trim() {
                "forward" => cfg.forward = val,
                "back" => cfg.back = val,
                "left" => cfg.left = val,
                "right" => cfg.right = val,
                "jump" => cfg.jump = val,
                "sneak" => cfg.sneak = val,
                "sprint" => cfg.sprint = val,
                "inventory" => cfg.inventory = val,
                "drop" => cfg.drop = val,
                "swap_offhand" => cfg.swap_offhand = val,
                "chat" => cfg.chat = val,
                "perspective" => cfg.perspective = val,
                "screenshot" => cfg.screenshot = val,
                "hide_hud" => cfg.hide_hud = val,
                _ => {}
            }
        }
        cfg
    }

    #[allow(dead_code)]
    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let body = format!(
            "forward={}\nback={}\nleft={}\nright={}\njump={}\nsneak={}\nsprint={}\ninventory={}\ndrop={}\nswap_offhand={}\nchat={}\nperspective={}\nscreenshot={}\nhide_hud={}\n",
            self.forward,
            self.back,
            self.left,
            self.right,
            self.jump,
            self.sneak,
            self.sprint,
            self.inventory,
            self.drop,
            self.swap_offhand,
            self.chat,
            self.perspective,
            self.screenshot,
            self.hide_hud
        );
        let _ = std::fs::write(path, body);
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum SoundCategory {
    Master,
    Music,
    Blocks,
    Hostile,
    Players,
    Ui,
}

#[derive(Clone, Debug)]
pub struct SoundMixerConfig {
    pub master: f32,
    pub music: f32,
    pub blocks: f32,
    pub hostile: f32,
    pub players: f32,
    pub ui: f32,
}

impl Default for SoundMixerConfig {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 0.65,
            blocks: 1.0,
            hostile: 1.0,
            players: 1.0,
            ui: 0.9,
        }
    }
}

impl SoundMixerConfig {
    /// Compute Vanilla 3D distance-attenuated gain (16-block rolloff radius).
    pub fn gain_3d(
        &self,
        cat: SoundCategory,
        listener: [f32; 3],
        src: [f32; 3],
        base_vol: f32,
    ) -> f32 {
        let cat_vol = match cat {
            SoundCategory::Master => 1.0,
            SoundCategory::Music => self.music,
            SoundCategory::Blocks => self.blocks,
            SoundCategory::Hostile => self.hostile,
            SoundCategory::Players => self.players,
            SoundCategory::Ui => self.ui,
        };
        let dx = src[0] - listener[0];
        let dy = src[1] - listener[1];
        let dz = src[2] - listener[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let max_dist = (16.0 * base_vol.max(1.0)).max(16.0);
        let atten = (1.0 - dist / max_dist).clamp(0.0, 1.0);
        (self.master * cat_vol * base_vol * atten).clamp(0.0, 1.0)
    }
}

// ─────────────────────────── 5. Vanilla Villager Trading ───────────────────────────

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VillagerProfession {
    Farmer,
    Librarian,
    Armorer,
    Weaponsmith,
    Cleric,
    Cartographer,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum VillagerLevel {
    Novice,
    Apprentice,
    Journeyman,
    Expert,
    Master,
}

impl VillagerLevel {
    pub fn min_xp(self) -> u32 {
        match self {
            Self::Novice => 0,
            Self::Apprentice => 10,
            Self::Journeyman => 70,
            Self::Expert => 150,
            Self::Master => 250,
        }
    }

    pub fn from_xp(xp: u32) -> Self {
        match xp {
            0..=9 => Self::Novice,
            10..=69 => Self::Apprentice,
            70..=149 => Self::Journeyman,
            150..=249 => Self::Expert,
            _ => Self::Master,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Novice => "NOVICE",
            Self::Apprentice => "APPRENTICE",
            Self::Journeyman => "JOURNEYMAN",
            Self::Expert => "EXPERT",
            Self::Master => "MASTER",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TradeOffer {
    pub cost_item: &'static str,
    pub cost_count: u8,
    pub result_item: &'static str,
    pub result_count: u8,
    pub uses: u32,
    pub max_uses: u32,
    pub demand: i32,
    pub xp_reward: u32,
}

#[derive(Clone, Debug)]
pub struct VillagerTrader {
    pub profession: VillagerProfession,
    pub xp: u32,
    pub level: VillagerLevel,
    pub offers: Vec<TradeOffer>,
    pub restocks_today: u8,
}

impl VillagerTrader {
    pub const MAX_RESTOCKS_PER_DAY: u8 = 2;

    pub fn new(profession: VillagerProfession, offers: Vec<TradeOffer>) -> Self {
        Self {
            profession,
            xp: 0,
            level: VillagerLevel::Novice,
            offers,
            restocks_today: 0,
        }
    }

    /// Canonical singleplayer local trader backed by the 6 UI trade offers in `VILLAGER_TRADES`.
    pub fn default_local_trader() -> Self {
        Self::new(
            VillagerProfession::Farmer,
            vec![
                TradeOffer {
                    cost_item: "wheat",
                    cost_count: 15,
                    result_item: "emerald",
                    result_count: 1,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "coal",
                    cost_count: 15,
                    result_item: "emerald",
                    result_count: 1,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 1,
                    result_item: "bread",
                    result_count: 4,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 3,
                    result_item: "iron_pickaxe",
                    result_count: 1,
                    uses: 0,
                    max_uses: 12,
                    demand: 0,
                    xp_reward: 5,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 5,
                    result_item: "ender_pearl",
                    result_count: 1,
                    uses: 0,
                    max_uses: 12,
                    demand: 0,
                    xp_reward: 10,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 8,
                    result_item: "totem_of_undying",
                    result_count: 1,
                    uses: 0,
                    max_uses: 3,
                    demand: 0,
                    xp_reward: 30,
                },
            ],
        )
    }

    pub fn effective_cost(&self, offer_idx: usize, hero_of_village_level: u8) -> Option<u8> {
        let offer = self.offers.get(offer_idx)?;
        let base = offer.cost_count as i32;
        let demand_adj = (offer.demand as f32 * offer.cost_count as f32 * 0.05).floor() as i32;
        let hero_discount = if hero_of_village_level > 0 {
            let pct = (0.30 + 0.0625 * (hero_of_village_level - 1) as f32).min(1.0);
            ((pct * offer.cost_count as f32).floor() as i32).max(1)
        } else {
            0
        };
        Some(
            base.saturating_add(demand_adj)
                .saturating_sub(hero_discount)
                .clamp(1, 64) as u8,
        )
    }

    pub fn execute_trade(&mut self, offer_idx: usize) -> Option<(&'static str, u8)> {
        let offer = self.offers.get_mut(offer_idx)?;
        if offer.uses >= offer.max_uses {
            return None;
        }
        offer.uses += 1;
        let xp_gain = offer.xp_reward;
        let result = (offer.result_item, offer.result_count);
        self.xp = self.xp.saturating_add(xp_gain);
        self.level = VillagerLevel::from_xp(self.xp);
        Some(result)
    }

    pub fn restock(&mut self) -> bool {
        if self.restocks_today >= Self::MAX_RESTOCKS_PER_DAY {
            return false;
        }
        for offer in &mut self.offers {
            let unused = i64::from(offer.max_uses.saturating_sub(offer.uses));
            let next_demand = i64::from(offer.demand) + i64::from(offer.uses) - unused;
            offer.demand = next_demand.clamp(0, i64::from(i32::MAX)) as i32;
            offer.uses = 0;
        }
        self.restocks_today += 1;
        true
    }

    pub fn reset_daily_restocks(&mut self) {
        self.restocks_today = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_registry_resolves_glow_colors_for_players_and_uuids() {
        let mut reg = TeamRegistry::default();
        let mob_uuid = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x32, 0x54, 0x76, 0x98, 0xba,
            0xdc, 0xfe,
        ];
        let mob_uuid_str = "01234567-89ab-cdef-1032-547698badcfe".to_string();
        reg.apply(
            "red".into(),
            0,
            "".into(),
            "".into(),
            12,
            vec!["Alex".into()],
        );
        reg.apply(
            "aqua".into(),
            0,
            "".into(),
            "".into(),
            11,
            vec![mob_uuid_str],
        );
        assert_eq!(
            reg.resolve_entity_glow_color(Some("Alex"), [0u8; 16]),
            [1.0, 85.0 / 255.0, 85.0 / 255.0]
        );
        assert_eq!(
            reg.resolve_entity_glow_color(None, mob_uuid),
            [85.0 / 255.0, 1.0, 1.0]
        );
        assert_eq!(
            reg.resolve_entity_glow_color(Some("Unknown"), [0u8; 16]),
            [1.0, 1.0, 1.0]
        );
    }

    #[test]
    fn team_registry_formats_colored_prefix_and_suffix() {
        let mut reg = TeamRegistry::default();
        reg.apply(
            "red".into(),
            0,
            "[RED] ".into(),
            " *".into(),
            12,
            vec!["Alex".into()],
        );
        assert_eq!(reg.format_name("Alex"), "§c[RED] Alex *§r");
        assert_eq!(reg.format_name("Steve"), "Steve");
    }

    #[test]
    fn world_border_warning_scales_near_edge() {
        let mut wb = WorldBorderState::default();
        wb.init(0.0, 0.0, 100.0, 100.0, 0, 10);
        assert_eq!(wb.warning_intensity(0.0, 0.0), 0.0);
        assert!((wb.warning_intensity(45.0, 0.0) - 0.5).abs() < 0.01);
        assert_eq!(wb.warning_intensity(55.0, 0.0), 1.0);
    }

    #[test]
    fn debug_charts_f3_1_2_3_emit_hud_vertices() {
        let mut g = FrameTimeGraph::default();
        g.push_dt(0.016);
        g.push_ping(42.0);
        g.visible = true;
        g.show_pie = true;
        g.show_net = true;
        let mut verts = Vec::new();
        g.append_hud(&mut verts, 16.0 / 9.0);
        assert!(verts.len() > 60, "F3+1/2/3 charts should emit HUD geometry");
    }

    #[test]
    fn sound_mixer_3d_rolloff_decays_to_zero_at_16_blocks() {
        let mix = SoundMixerConfig::default();
        assert!((mix.gain_3d(SoundCategory::Blocks, [0.0; 3], [0.0; 3], 1.0) - 1.0).abs() < 1e-4);
        assert_eq!(
            mix.gain_3d(SoundCategory::Blocks, [0.0; 3], [20.0, 0.0, 0.0], 1.0),
            0.0
        );
    }

    #[test]
    fn villager_trading_levels_up_discounts_and_restocks_twice_per_day() {
        assert_eq!(VillagerLevel::Novice.min_xp(), 0);
        assert_eq!(VillagerLevel::Apprentice.min_xp(), 10);
        assert_eq!(VillagerLevel::Journeyman.min_xp(), 70);
        assert_eq!(VillagerLevel::Expert.min_xp(), 150);
        assert_eq!(VillagerLevel::Master.min_xp(), 250);

        let mut trader = VillagerTrader::new(
            VillagerProfession::Farmer,
            vec![TradeOffer {
                cost_item: "wheat",
                cost_count: 20,
                result_item: "emerald",
                result_count: 1,
                uses: 0,
                max_uses: 2,
                demand: 0,
                xp_reward: 5,
            }],
        );
        assert_eq!(trader.effective_cost(0, 0), Some(20));
        assert_eq!(trader.effective_cost(0, 1), Some(14));

        assert_eq!(trader.execute_trade(0), Some(("emerald", 1)));
        assert_eq!(trader.level, VillagerLevel::Novice);
        assert_eq!(trader.execute_trade(0), Some(("emerald", 1)));
        assert_eq!(trader.xp, 10);
        assert_eq!(trader.level, VillagerLevel::Apprentice);
        assert_eq!(trader.execute_trade(0), None);

        assert!(trader.restock());
        assert_eq!(trader.offers[0].uses, 0);
        assert_eq!(trader.offers[0].demand, 2);
        assert_eq!(trader.effective_cost(0, 0), Some(22));
        assert!(trader.restock());
        assert!(!trader.restock());
    }
}
