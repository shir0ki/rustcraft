//! Dedicated Java Edition vs. Bedrock Edition separation layer.
//!
//! Keeps Java Edition (`26.4.1`, Proto `779`) and Bedrock Edition (`26.71`, Proto `2259`)
//! cleanly separated across UI layout, notification/toast presentation, combat/HUD feedback,
//! chat placement, and server filtering so the two editions never blur together.

#![allow(dead_code)]

use rc_proto::{
    BEDROCK_LATEST_PROTOCOL, BEDROCK_LATEST_VERSION, JAVA_LATEST_PROTOCOL, JAVA_LATEST_VERSION,
    ServerEdition,
};

use crate::renderer::{HudTexVertex, HudVertex, push_tiled_gui_sprite};
#[cfg(feature = "bedrock-experimental")]
use crate::ui::font::draw_text_centered;
use crate::ui::font::{draw_text_left, push_rect};
use crate::ui::theme::UiTheme;

/// Edition-specific toast/notification category.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NoticeKind {
    /// General system notice / toggle feedback.
    System,
    /// Java "Advancement Made!" or Bedrock "Achievement Unlocked!"
    Milestone,
    /// Connection / protocol status.
    Network,
}

#[derive(Clone, Debug)]
pub struct EditionNotice {
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
    pub elapsed: f32,
    pub duration: f32,
}

/// Manages active edition profile, distinct Java/Bedrock notifications,
/// Java combat attack-cooldown bar, and Bedrock Paper Doll animation state.
#[derive(Debug)]
pub struct EditionState {
    pub edition: ServerEdition,
    pub notices: Vec<EditionNotice>,
    /// Java 1.9+ melee attack cooldown (`0.0` = just swung, `1.0` = fully charged).
    pub java_attack_charge: f32,
    /// Bedrock Paper Doll visibility timer (shown while moving/sneaking/sprinting/swinging).
    pub paper_doll_timer: f32,
    pub paper_doll_sneaking: bool,
    pub paper_doll_sprinting: bool,
    pub paper_doll_phase: f32,
}

impl EditionState {
    pub fn new(edition: ServerEdition) -> Self {
        Self {
            edition,
            notices: Vec::new(),
            java_attack_charge: 1.0,
            paper_doll_timer: 3.0,
            paper_doll_sneaking: false,
            paper_doll_sprinting: false,
            paper_doll_phase: 0.0,
        }
    }

    pub fn from_theme(theme: UiTheme) -> Self {
        Self::new(match theme {
            UiTheme::Java => ServerEdition::Java,
            UiTheme::Bedrock => ServerEdition::Bedrock,
        })
    }

    /// Exact edition-specific eye height: Java sneaks down to 1.27 blocks, Bedrock to 1.54 blocks.
    pub fn eye_height(&self, sneaking: bool) -> f32 {
        if !sneaking {
            1.62
        } else {
            match self.edition {
                ServerEdition::Java => 1.27,
                ServerEdition::Bedrock => 1.54,
            }
        }
    }

    pub fn ui_theme(&self) -> UiTheme {
        match self.edition {
            ServerEdition::Java => UiTheme::Java,
            ServerEdition::Bedrock => UiTheme::Bedrock,
        }
    }

    pub fn version_banner(&self) -> String {
        match self.edition {
            ServerEdition::Java => {
                format!("JAVA EDITION {JAVA_LATEST_VERSION} (PROTO {JAVA_LATEST_PROTOCOL})")
            }
            ServerEdition::Bedrock => {
                format!(
                    "BEDROCK EDITION {BEDROCK_LATEST_VERSION} (PROTO {BEDROCK_LATEST_PROTOCOL})"
                )
            }
        }
    }

    pub fn switch_to(&mut self, next: ServerEdition) {
        #[cfg(not(feature = "bedrock-experimental"))]
        if next == ServerEdition::Bedrock {
            self.push_notice(
                NoticeKind::System,
                "BEDROCK EXPERIMENTAL DISABLED",
                "Rebuild with --features bedrock-experimental",
            );
            return;
        }
        if self.edition != next {
            self.edition = next;
            self.notices.clear();
            let title = match next {
                ServerEdition::Java => "JAVA EDITION MODE",
                ServerEdition::Bedrock => "BEDROCK EDITION MODE",
            };
            self.push_notice(NoticeKind::System, title, self.version_banner());
        }
    }

    pub fn toggle(&mut self) -> ServerEdition {
        let next = match self.edition {
            ServerEdition::Java => ServerEdition::Bedrock,
            ServerEdition::Bedrock => ServerEdition::Java,
        };
        self.switch_to(next);
        next
    }

    pub fn push_notice(
        &mut self,
        kind: NoticeKind,
        title: impl Into<String>,
        body: impl Into<String>,
    ) {
        self.notices.push(EditionNotice {
            kind,
            title: title.into(),
            body: body.into(),
            elapsed: 0.0,
            duration: 3.6,
        });
        if self.notices.len() > 3 {
            self.notices.remove(0);
        }
    }

    /// Trigger melee swing feedback (Java resets 0.6s attack cooldown; Bedrock wakes Paper Doll).
    pub fn on_swing(&mut self) {
        match self.edition {
            ServerEdition::Java => {
                self.java_attack_charge = 0.0;
            }
            ServerEdition::Bedrock => {
                self.java_attack_charge = 1.0;
                self.paper_doll_timer = 2.5;
            }
        }
    }

    pub fn step(&mut self, dt: f32, moving: bool, sneaking: bool, sprinting: bool) {
        for n in &mut self.notices {
            n.elapsed += dt;
        }
        self.notices.retain(|n| n.elapsed < n.duration);

        // Java 1.9+ sword/tool attack charge recovery (~0.625s)
        if self.edition == ServerEdition::Java {
            self.java_attack_charge = (self.java_attack_charge + dt * 1.6).min(1.0);
        } else {
            self.java_attack_charge = 1.0;
        }

        // Bedrock Paper Doll state
        self.paper_doll_sneaking = sneaking;
        self.paper_doll_sprinting = sprinting;
        if moving || sneaking || sprinting {
            self.paper_doll_timer = 2.5;
            self.paper_doll_phase += dt * if sprinting { 10.0 } else { 6.0 };
        } else {
            self.paper_doll_timer = (self.paper_doll_timer - dt).max(0.0);
        }
    }
}

/// Render edition-authentic notifications & feedback overlays:
/// - **Java Edition**: Top-right dark pixel-bordered Toast cards + under-crosshair attack cooldown bar.
/// - **Bedrock Edition**: Top-center OreUI Emerald Drop-down Banner + top-left animated Paper Doll.
pub fn append_edition_feedback_hud(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &EditionState,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    in_game: bool,
) {
    let safe_aspect = aspect.max(0.5);

    // 1. Notifications / Toasts (distinct position, chrome, and animation per edition!)
    match state.edition {
        ServerEdition::Java => {
            // Java Edition: Top-right classic Advancement/System Toast cards sliding in from the right
            let card_h = 0.115;
            // Preserve official 160x32 (5:1) toast sprite aspect ratio in screen space
            let card_w = (card_h * 5.0) / safe_aspect;
            let mut y1 = 0.96;
            for n in &state.notices {
                let slide = toast_slide_factor(n.elapsed, n.duration);
                let x1 = 0.98 + (1.0 - slide) * (card_w + 0.08);
                let x0 = x1 - card_w;
                let y0 = y1 - card_h;

                let is_recipe = n.title.to_ascii_lowercase().contains("recipe");
                let toast_spr = if is_recipe {
                    hud_sprites.toast_recipe.as_ref()
                } else if n.kind == NoticeKind::Milestone {
                    hud_sprites.toast_advancement.as_ref()
                } else {
                    hud_sprites
                        .toast_system
                        .as_ref()
                        .or(hud_sprites.toast_advancement.as_ref())
                };
                if let Some(spr) = toast_spr {
                    // Authentic 1:1 Vanilla 26.4.1 official toast sprite (`toast/advancement.png`, `recipe.png`, `system.png`)
                    push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
                } else if is_recipe {
                    push_rect(
                        bg_out,
                        x0 - 0.006,
                        y0 - 0.006,
                        x1 + 0.006,
                        y1 + 0.006,
                        [0.06, 0.06, 0.07, 0.96],
                    );
                    push_rect(bg_out, x0, y0, x1, y1, [0.96, 0.96, 0.96, 0.98]);
                    push_rect(
                        bg_out,
                        x0 + 0.005,
                        y0 + 0.005,
                        x1 - 0.005,
                        y1 - 0.005,
                        [0.85, 0.85, 0.87, 0.98],
                    );
                } else {
                    push_rect(
                        bg_out,
                        x0 - 0.006,
                        y0 - 0.006,
                        x1 + 0.006,
                        y1 + 0.006,
                        [0.04, 0.04, 0.05, 0.96],
                    );
                    push_rect(bg_out, x0, y0, x1, y1, [0.46, 0.46, 0.50, 0.96]);
                    push_rect(
                        bg_out,
                        x0 + 0.005,
                        y0 + 0.005,
                        x1 - 0.005,
                        y1 - 0.005,
                        [0.14, 0.14, 0.16, 0.97],
                    );
                }

                let accent = match n.kind {
                    NoticeKind::Milestone => [0.98, 0.88, 0.24, 1.0], // Classic Java gold
                    NoticeKind::Network => [0.40, 0.85, 0.98, 1.0],
                    NoticeKind::System => [0.96, 0.96, 0.56, 1.0],
                };
                let tx = if toast_spr.is_some() {
                    x0 + 0.042
                } else {
                    let icon_s = card_h * 0.62;
                    let icon_w = icon_s / safe_aspect;
                    let ix0 = x0 + 0.016;
                    let iy0 = y0 + (card_h - icon_s) * 0.5;
                    push_rect(top_out, ix0, iy0, ix0 + icon_w, iy0 + icon_s, accent);
                    ix0 + icon_w + 0.016
                };
                let max_text_w = (x1 - tx - 0.018).max(0.08);
                let title_col = if is_recipe {
                    [0.34, 0.08, 0.52, 1.0]
                } else {
                    accent
                };
                let body_col = if is_recipe {
                    [0.12, 0.12, 0.14, 0.98]
                } else {
                    [0.94, 0.95, 0.98, 0.98]
                };
                let fit_scale = |txt: &str, base: f32| -> f32 {
                    let units: f32 = txt
                        .chars()
                        .map(|c| if c.is_ascii() { 1.0 } else { 1.85 })
                        .sum::<f32>()
                        .max(1.0);
                    ((max_text_w * safe_aspect) / (units * 6.2)).clamp(0.0022, base)
                };
                let title_scale = fit_scale(&n.title, 0.0040);
                let body_scale = fit_scale(&n.body, 0.0034);
                draw_text_left(
                    top_out,
                    &n.title,
                    tx,
                    y1 - 0.030,
                    title_scale,
                    safe_aspect,
                    title_col,
                );
                draw_text_left(
                    top_out,
                    &n.body,
                    tx,
                    y0 + 0.020,
                    body_scale,
                    safe_aspect,
                    body_col,
                );
                y1 -= card_h + 0.018;
            }
        }
        #[cfg(not(feature = "bedrock-experimental"))]
        ServerEdition::Bedrock => {}
        #[cfg(feature = "bedrock-experimental")]
        ServerEdition::Bedrock => {
            // Bedrock Edition: Top-center sleek OreUI drop-down Achievement/Notice banner
            let card_w = (0.86 / safe_aspect).clamp(0.56, 0.88);
            let card_h = 0.105;
            let mut base_y1 = 0.97;
            for n in &state.notices {
                let slide = toast_slide_factor(n.elapsed, n.duration);
                let y1 = base_y1 + (1.0 - slide) * 0.22;
                let y0 = y1 - card_h;
                let x0 = -card_w * 0.5;
                let x1 = card_w * 0.5;

                let bar_col = match n.kind {
                    NoticeKind::Milestone => [0.24, 0.72, 0.28, 1.0], // OreUI Emerald
                    NoticeKind::Network => [0.18, 0.68, 0.94, 1.0],
                    NoticeKind::System => [0.24, 0.52, 0.15, 1.0],
                };
                push_rect(bg_out, x0, y0, x1, y1, [0.10, 0.11, 0.13, 0.92]);
                push_rect(bg_out, x0, y1 - 0.010, x1, y1, bar_col);
                draw_text_centered(
                    top_out,
                    &n.title.to_ascii_uppercase(),
                    0.0,
                    y1 - 0.036,
                    0.0046,
                    safe_aspect,
                    [0.58, 0.96, 0.52, 1.0],
                );
                draw_text_centered(
                    top_out,
                    &n.body.to_ascii_uppercase(),
                    0.0,
                    y0 + 0.030,
                    0.0038,
                    safe_aspect,
                    [0.96, 0.97, 0.99, 0.98],
                );
                base_y1 -= card_h + 0.016;
            }
        }
    }

    if !in_game {
        return;
    }

    // 2. Edition-exclusive In-Game Feedback
    match state.edition {
        ServerEdition::Java => {
            // Attack cooldown indicator is rendered exclusively by `vanilla_polish::draw_java_attack_cooldown`.
        }
        #[cfg(not(feature = "bedrock-experimental"))]
        ServerEdition::Bedrock => {}
        #[cfg(feature = "bedrock-experimental")]
        ServerEdition::Bedrock => {
            // Bedrock Edition Top-Left Animated Paper Doll (shows sneaking/sprinting/walking posture)
            if state.paper_doll_timer > 0.02 {
                let a = (state.paper_doll_timer.min(0.4) / 0.4).clamp(0.0, 1.0);
                let cx = -0.89;
                let base_y = 0.56;
                let crouch_drop = if state.paper_doll_sneaking {
                    -0.018
                } else {
                    0.0
                };
                let lean = if state.paper_doll_sprinting {
                    0.012 / safe_aspect
                } else {
                    0.0
                };
                let swing = state.paper_doll_phase.sin() * 0.012;
                let u = 0.024;
                let uw = u / safe_aspect;

                // Subtle dark backing badge
                push_rect(
                    bg_out,
                    cx - uw * 1.9,
                    base_y - u * 0.5,
                    cx + uw * 1.9,
                    base_y + u * 4.5,
                    [0.06, 0.08, 0.11, 0.42 * a],
                );
                // Legs (blue jeans)
                push_rect(
                    top_out,
                    cx - uw * 0.52,
                    base_y + swing.max(0.0),
                    cx - uw * 0.05,
                    base_y + u * 1.5,
                    [0.22, 0.30, 0.62, a],
                );
                push_rect(
                    top_out,
                    cx + uw * 0.05,
                    base_y + (-swing).max(0.0),
                    cx + uw * 0.52,
                    base_y + u * 1.5,
                    [0.19, 0.26, 0.56, a],
                );
                // Torso (cyan tunic)
                push_rect(
                    top_out,
                    cx - uw * 0.60 + lean * 0.5,
                    base_y + u * 1.5 + crouch_drop,
                    cx + uw * 0.60 + lean * 0.5,
                    base_y + u * 2.95 + crouch_drop,
                    [0.16, 0.66, 0.72, a],
                );
                // Arms (skin tone)
                push_rect(
                    top_out,
                    cx - uw * 1.05 + lean * 0.5,
                    base_y + u * 1.6 + crouch_drop - swing,
                    cx - uw * 0.62 + lean * 0.5,
                    base_y + u * 2.9 + crouch_drop,
                    [0.84, 0.66, 0.52, a],
                );
                push_rect(
                    top_out,
                    cx + uw * 0.62 + lean * 0.5,
                    base_y + u * 1.6 + crouch_drop + swing,
                    cx + uw * 1.05 + lean * 0.5,
                    base_y + u * 2.9 + crouch_drop,
                    [0.84, 0.66, 0.52, a],
                );
                // Head + Hair
                push_rect(
                    top_out,
                    cx - uw * 0.55 + lean,
                    base_y + u * 2.98 + crouch_drop,
                    cx + uw * 0.55 + lean,
                    base_y + u * 4.02 + crouch_drop,
                    [0.86, 0.68, 0.54, a],
                );
                push_rect(
                    top_out,
                    cx - uw * 0.55 + lean,
                    base_y + u * 3.72 + crouch_drop,
                    cx + uw * 0.55 + lean,
                    base_y + u * 4.05 + crouch_drop,
                    [0.28, 0.18, 0.12, a],
                );
            }
        }
    }
}

fn toast_slide_factor(elapsed: f32, duration: f32) -> f32 {
    if elapsed < 0.22 {
        (elapsed / 0.22).clamp(0.0, 1.0)
    } else if elapsed > duration - 0.28 {
        ((duration - elapsed) / 0.28).clamp(0.0, 1.0)
    } else {
        1.0
    }
}
