//! Bedrock Edition Native HUD & Server UI Subsystem:
//! - **Paper Doll** (top-left animated mini-player visible only in Bedrock mode while sprinting, sneaking, swimming, or gliding)
//! - **ModalFormRequest (`0x64`) / ModalFormResponse (`0x65`)** OreUI server menus (`form`, `modal`, `custom_form`)
//! - **Emote Wheel (`0x8A`)** quick 4-way gesture selector (`B` key in Bedrock mode).

#![allow(dead_code)]

use rc_proto::ServerEdition;

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_left, push_rect};

/// Parsed Bedrock `ModalFormRequest (0x64)` form payload.
#[derive(Clone, Debug)]
pub enum BedrockFormKind {
    /// Simple list of buttons (`"type":"form"`). Clicking button `i` replies with `"i"`.
    Simple {
        title: String,
        content: String,
        buttons: Vec<String>,
    },
    /// Two-button confirmation dialog (`"type":"modal"`). Replies `"true"` or `"false"`.
    Modal {
        title: String,
        content: String,
        button1: String,
        button2: String,
    },
    /// Custom form (`"type":"custom_form"`).
    Custom { title: String, fields: Vec<String> },
}

/// Active Bedrock native UI state (Paper Doll timer, Modal Form, Emote Wheel).
#[derive(Clone, Debug, Default)]
pub struct BedrockNativeUiState {
    pub paper_doll_alpha: f32,
    pub paper_doll_hold_secs: f32,
    pub paper_doll_walk_phase: f32,
    pub active_form: Option<(u32, BedrockFormKind)>,
    pub form_selected_idx: usize,
    pub emote_wheel_open: bool,
    pub last_emote_label: Option<(String, f32)>,
}

impl BedrockNativeUiState {
    /// Update Bedrock Paper Doll visibility: appears automatically when sprinting, sneaking, swimming, or gliding.
    pub fn tick_paper_doll(
        &mut self,
        dt: f32,
        edition: ServerEdition,
        moving_fast_or_posed: bool,
        speed: f32,
    ) {
        if edition != ServerEdition::Bedrock {
            self.paper_doll_alpha = 0.0;
            return;
        }
        if moving_fast_or_posed {
            self.paper_doll_hold_secs = 2.6;
        } else {
            self.paper_doll_hold_secs = (self.paper_doll_hold_secs - dt).max(0.0);
        }
        let target = if self.paper_doll_hold_secs > 0.0 {
            1.0
        } else {
            0.0
        };
        self.paper_doll_alpha += (target - self.paper_doll_alpha) * (dt * 7.5).clamp(0.0, 1.0);
        self.paper_doll_walk_phase =
            (self.paper_doll_walk_phase + dt * (2.5 + speed * 3.0)) % std::f32::consts::TAU;

        if let Some((_, ref mut ttl)) = self.last_emote_label {
            *ttl -= dt;
            if *ttl <= 0.0 {
                self.last_emote_label = None;
            }
        }
    }

    /// Open a Bedrock server form from raw JSON received in `ModalFormRequest (0x64)`.
    pub fn open_form(&mut self, form_id: u32, raw_json: &str) {
        self.active_form = Some((form_id, parse_bedrock_form_json(raw_json)));
        self.form_selected_idx = 0;
    }

    /// Confirm the currently highlighted form option, returning `(form_id, response_json)` to send in `0x65`.
    pub fn submit_selected(&mut self) -> Option<(u32, String)> {
        let (id, kind) = self.active_form.take()?;
        let reply = match kind {
            BedrockFormKind::Simple { .. } => format!("{}", self.form_selected_idx),
            BedrockFormKind::Modal { .. } => {
                if self.form_selected_idx == 0 {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            BedrockFormKind::Custom { fields, .. } => {
                let nulls = vec!["null"; fields.len().max(1)].join(",");
                format!("[{nulls}]")
            }
        };
        Some((id, reply))
    }

    /// Cancel the open form, returning `(form_id, "null")`.
    pub fn cancel_form(&mut self) -> Option<(u32, String)> {
        let (id, _) = self.active_form.take()?;
        Some((id, "null".to_owned()))
    }
}

/// Lightweight zero-dep Bedrock Form JSON parser.
pub fn parse_bedrock_form_json(json: &str) -> BedrockFormKind {
    let ftype = extract_field(json, "type").unwrap_or_else(|| "form".to_owned());
    let title = extract_field(json, "title").unwrap_or_else(|| "服务器菜单".to_owned());
    let content = extract_field(json, "content").unwrap_or_default();
    match ftype.as_str() {
        "modal" => BedrockFormKind::Modal {
            title,
            content,
            button1: extract_field(json, "button1").unwrap_or_else(|| "确认".to_owned()),
            button2: extract_field(json, "button2").unwrap_or_else(|| "取消".to_owned()),
        },
        "custom_form" => {
            let fields = extract_all_fields(json, "text");
            BedrockFormKind::Custom { title, fields }
        }
        _ => {
            let buttons = extract_all_fields(json, "text");
            BedrockFormKind::Simple {
                title,
                content,
                buttons: if buttons.is_empty() {
                    vec!["确定".to_owned()]
                } else {
                    buttons
                },
            }
        }
    }
}

fn extract_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)? + needle.len();
    let rest = json[pos..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn extract_all_fields(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = json[cursor..].find(&needle) {
        let pos = cursor + rel + needle.len();
        let after_key = json[pos..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            let after_ws = after_colon.trim_start();
            if let Some(val_start) = after_ws.strip_prefix('"') {
                if let Some(end) = val_start.find('"') {
                    out.push(val_start[..end].to_owned());
                    let consumed = (val_start.as_ptr() as usize - json.as_ptr() as usize) + end + 1;
                    cursor = consumed;
                    continue;
                }
            }
        }
        cursor = pos;
    }
    out
}

/// Draw the classic Bedrock top-left Paper Doll animated mini-avatar.
pub fn draw_bedrock_paper_doll(
    verts: &mut Vec<HudVertex>,
    state: &BedrockNativeUiState,
    sneaking: bool,
    gliding: bool,
    aspect: f32,
) {
    let a = state.paper_doll_alpha;
    if a <= 0.02 {
        return;
    }
    let cx = -0.89;
    let cy = 0.72;
    let s = 1.0 / aspect.max(0.5);
    let swing = state.paper_doll_walk_phase.sin() * 0.018;
    let crouch_y = if sneaking { -0.016 } else { 0.0 };

    // Subtle Bedrock OreUI card backing
    push_rect(
        verts,
        cx - 0.06 * s,
        cy - 0.11,
        cx + 0.06 * s,
        cy + 0.11,
        [0.06, 0.08, 0.10, 0.42 * a],
    );

    if gliding {
        // Horizontal Elytra silhouette
        push_rect(
            verts,
            cx - 0.045 * s,
            cy - 0.015,
            cx + 0.045 * s,
            cy + 0.015,
            [0.22, 0.68, 0.72, a],
        );
        push_rect(
            verts,
            cx - 0.032 * s,
            cy + 0.015,
            cx + 0.032 * s,
            cy + 0.042,
            [0.58, 0.60, 0.68, a],
        );
        return;
    }

    // Head
    push_rect(
        verts,
        cx - 0.022 * s,
        cy + 0.042 + crouch_y,
        cx + 0.022 * s,
        cy + 0.088 + crouch_y,
        [0.86, 0.68, 0.54, a],
    );
    // Torso
    push_rect(
        verts,
        cx - 0.022 * s,
        cy - 0.018 + crouch_y,
        cx + 0.022 * s,
        cy + 0.040 + crouch_y,
        [0.16, 0.64, 0.72, a],
    );
    // Swinging arms
    push_rect(
        verts,
        cx - 0.036 * s,
        cy - 0.014 + swing + crouch_y,
        cx - 0.023 * s,
        cy + 0.038 + swing + crouch_y,
        [0.80, 0.62, 0.48, a],
    );
    push_rect(
        verts,
        cx + 0.023 * s,
        cy - 0.014 - swing + crouch_y,
        cx + 0.036 * s,
        cy + 0.038 - swing + crouch_y,
        [0.80, 0.62, 0.48, a],
    );
    // Swinging legs
    push_rect(
        verts,
        cx - 0.021 * s,
        cy - 0.082 - swing,
        cx - 0.002 * s,
        cy - 0.020,
        [0.22, 0.24, 0.56, a],
    );
    push_rect(
        verts,
        cx + 0.002 * s,
        cy - 0.082 + swing,
        cx + 0.021 * s,
        cy - 0.020,
        [0.22, 0.24, 0.56, a],
    );
}

/// Draw an open Bedrock `ModalFormRequest` dialog in authentic OreUI emerald-accented style.
pub fn draw_bedrock_modal_form(
    verts: &mut Vec<HudVertex>,
    state: &BedrockNativeUiState,
    aspect: f32,
) {
    let Some((_, ref kind)) = state.active_form else {
        return;
    };
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.58]);
    // OreUI slate modal card with top emerald bar
    push_rect(verts, -0.56, -0.62, 0.56, 0.62, [0.14, 0.16, 0.19, 0.97]);
    push_rect(verts, -0.56, 0.56, 0.56, 0.62, [0.18, 0.72, 0.36, 1.0]);

    match kind {
        BedrockFormKind::Simple {
            title,
            content,
            buttons,
        } => {
            draw_text_left(
                verts,
                title,
                -0.50,
                0.575,
                0.0044,
                aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            if !content.is_empty() {
                draw_text_left(
                    verts,
                    content,
                    -0.50,
                    0.46,
                    0.0036,
                    aspect,
                    [0.86, 0.88, 0.90, 1.0],
                );
            }
            for (i, label) in buttons.iter().take(7).enumerate() {
                let y = 0.34 - i as f32 * 0.12;
                let selected = i == state.form_selected_idx;
                let bg = if selected {
                    [0.18, 0.72, 0.36, 0.96]
                } else {
                    [0.23, 0.25, 0.29, 0.94]
                };
                push_rect(verts, -0.48, y - 0.035, 0.48, y + 0.055, bg);
                let text = format!("[{}] {}", i + 1, label);
                draw_text_left(verts, &text, -0.44, y, 0.0040, aspect, [1.0, 1.0, 1.0, 1.0]);
            }
        }
        BedrockFormKind::Modal {
            title,
            content,
            button1,
            button2,
        } => {
            draw_text_left(
                verts,
                title,
                -0.50,
                0.575,
                0.0044,
                aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            draw_text_left(
                verts,
                content,
                -0.50,
                0.36,
                0.0038,
                aspect,
                [0.90, 0.92, 0.94, 1.0],
            );
            let c1 = if state.form_selected_idx == 0 {
                [0.18, 0.72, 0.36, 1.0]
            } else {
                [0.24, 0.26, 0.30, 1.0]
            };
            let c2 = if state.form_selected_idx == 1 {
                [0.76, 0.24, 0.24, 1.0]
            } else {
                [0.24, 0.26, 0.30, 1.0]
            };
            push_rect(verts, -0.48, -0.20, -0.04, -0.06, c1);
            push_rect(verts, 0.04, -0.20, 0.48, -0.06, c2);
            draw_text_left(
                verts,
                button1,
                -0.42,
                -0.145,
                0.0040,
                aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            draw_text_left(
                verts,
                button2,
                0.10,
                -0.145,
                0.0040,
                aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
        BedrockFormKind::Custom { title, fields } => {
            draw_text_left(
                verts,
                title,
                -0.50,
                0.575,
                0.0044,
                aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            for (i, f) in fields.iter().take(6).enumerate() {
                let y = 0.40 - i as f32 * 0.12;
                push_rect(
                    verts,
                    -0.48,
                    y - 0.03,
                    0.48,
                    y + 0.05,
                    [0.20, 0.22, 0.26, 0.92],
                );
                draw_text_left(verts, f, -0.44, y, 0.0038, aspect, [0.92, 0.94, 0.96, 1.0]);
            }
        }
    }
    draw_text_left(
        verts,
        "[↑/↓] 选择  |  [回车] 提交  |  [ESC] 关闭",
        -0.48,
        -0.56,
        0.0034,
        aspect,
        [0.75, 0.80, 0.84, 1.0],
    );
}

/// Draw the 4-way Bedrock Emote Wheel (`B` key).
pub fn draw_bedrock_emote_wheel(verts: &mut Vec<HudVertex>, aspect: f32) {
    let emotes = [
        (-0.36, 0.24, "[1] 挥手"),
        (0.06, 0.24, "[2] 跟我来"),
        (-0.36, -0.18, "[3] 在这里"),
        (0.06, -0.18, "[4] 鼓掌"),
    ];
    push_rect(verts, -0.44, -0.28, 0.44, 0.36, [0.10, 0.12, 0.15, 0.86]);
    draw_text_left(
        verts,
        "基岩版表情 [B]",
        -0.22,
        0.30,
        0.0042,
        aspect,
        [0.22, 0.86, 0.48, 1.0],
    );
    for (x, y, label) in emotes {
        push_rect(
            verts,
            x,
            y - 0.04,
            x + 0.32,
            y + 0.06,
            [0.18, 0.22, 0.26, 0.94],
        );
        draw_text_left(
            verts,
            label,
            x + 0.02,
            y,
            0.0036,
            aspect,
            [0.96, 0.98, 1.0, 1.0],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bedrock_simple_form_buttons() {
        let json = r#"{"type":"form","title":"Hub Menu","content":"Pick a game","buttons":[{"text":"SkyWars"},{"text":"BedWars"}]}"#;
        match parse_bedrock_form_json(json) {
            BedrockFormKind::Simple { title, buttons, .. } => {
                assert_eq!(title, "Hub Menu");
                assert_eq!(buttons, vec!["SkyWars", "BedWars"]);
            }
            _ => panic!("expected simple form"),
        }
    }
}
