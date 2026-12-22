//! Unified Vanilla Sidebar Scoreboard (Java Edition & Bedrock Edition).
//!
//! Tracks server objectives and scores, sorts top-15 entries descending by score
//! (matching Vanilla), and renders with distinct Java vs. Bedrock sidebar styling.

#![allow(dead_code)]

use std::collections::HashMap;

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_centered, draw_text_left, draw_text_right, push_rect};
use crate::ui::theme::UiTheme;

#[derive(Clone, Debug)]
pub struct ScoreObjective {
    pub display_name: String,
    /// `owner_key -> (display_label, score)`
    pub scores: HashMap<String, (String, i32)>,
}

#[derive(Default, Debug)]
pub struct ScoreboardState {
    pub objectives: HashMap<String, ScoreObjective>,
    pub sidebar_objective: Option<String>,
    pub list_objective: Option<String>,
    pub below_name_objective: Option<String>,
}

impl ScoreboardState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.objectives.clear();
        self.sidebar_objective = None;
        self.list_objective = None;
        self.below_name_objective = None;
    }

    pub fn upsert_objective(&mut self, name: String, display_name: String) {
        self.objectives
            .entry(name)
            .and_modify(|o| o.display_name = display_name.clone())
            .or_insert_with(|| ScoreObjective {
                display_name,
                scores: HashMap::new(),
            });
    }

    pub fn remove_objective(&mut self, name: &str) {
        self.objectives.remove(name);
        if self.sidebar_objective.as_deref() == Some(name) {
            self.sidebar_objective = None;
        }
    }

    pub fn set_display_slot(&mut self, position: i32, name: String) {
        let opt = if name.is_empty() { None } else { Some(name) };
        match position {
            0 => self.list_objective = opt,
            1 => self.sidebar_objective = opt,
            2 => self.below_name_objective = opt,
            _ => {}
        }
    }

    pub fn set_sidebar(&mut self, name: String) {
        self.set_display_slot(1, name);
    }

    pub fn list_score(&self, owner: &str) -> Option<i32> {
        let obj_name = self.list_objective.as_deref()?;
        self.objectives.get(obj_name)?.scores.get(owner).map(|(_, s)| *s)
    }

    pub fn below_name_label(&self, owner: &str) -> Option<String> {
        let obj_name = self.below_name_objective.as_deref()?;
        let obj = self.objectives.get(obj_name)?;
        let (_, score) = obj.scores.get(owner)?;
        Some(format!("{score} {}", obj.display_name))
    }

    pub fn set_score(&mut self, objective: &str, owner: String, label: Option<String>, score: i32) {
        let obj = self
            .objectives
            .entry(objective.to_owned())
            .or_insert_with(|| ScoreObjective {
                display_name: objective.to_owned(),
                scores: HashMap::new(),
            });
        let display = label.filter(|s| !s.is_empty()).unwrap_or_else(|| owner.clone());
        obj.scores.insert(owner, (display, score));
    }

    pub fn reset_score(&mut self, owner: &str, objective: Option<&str>) {
        match objective {
            Some(obj_name) => {
                if let Some(obj) = self.objectives.get_mut(obj_name) {
                    obj.scores.remove(owner);
                }
            }
            None => {
                for obj in self.objectives.values_mut() {
                    obj.scores.remove(owner);
                }
            }
        }
    }
}

/// Render the Vanilla right-center Sidebar Scoreboard (up to 15 sorted lines).
pub fn append_scoreboard_sidebar(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &ScoreboardState,
    theme: UiTheme,
) {
    let Some(active_name) = state.sidebar_objective.as_deref() else {
        return;
    };
    let Some(obj) = state.objectives.get(active_name) else {
        return;
    };
    if obj.scores.is_empty() {
        return;
    }

    let safe_aspect = aspect.max(0.5);
    let mut rows: Vec<(&str, i32)> = obj
        .scores
        .values()
        .map(|(label, score)| (label.as_str(), *score))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    rows.truncate(15);

    let row_h = 0.042;
    let header_h = 0.052;
    let panel_w = (0.58 / safe_aspect).clamp(0.36, 0.56);
    let panel_h = header_h + rows.len() as f32 * row_h + 0.012;
    let x1 = 0.99;
    let x0 = x1 - panel_w;
    let y1 = panel_h * 0.5;
    let y0 = -panel_h * 0.5;

    match theme {
        UiTheme::Java => {
            // Classic Java translucent dark grey header + slightly lighter dark body
            push_rect(out, x0, y1 - header_h, x1, y1, [0.0, 0.0, 0.0, 0.52]);
            push_rect(out, x0, y0, x1, y1 - header_h, [0.0, 0.0, 0.0, 0.36]);
        }
        UiTheme::Bedrock => {
            // Bedrock OreUI sleek dark card + emerald top accent line
            push_rect(out, x0, y0, x1, y1, [0.08, 0.10, 0.13, 0.68]);
            push_rect(out, x0, y1 - 0.007, x1, y1, [0.24, 0.62, 0.24, 0.96]);
        }
    }

    let title = obj.display_name.to_ascii_uppercase();
    draw_text_centered(
        out,
        &title,
        (x0 + x1) * 0.5,
        y1 - header_h * 0.5,
        0.0046,
        safe_aspect,
        [0.98, 0.96, 0.88, 1.0],
    );

    for (idx, (label, score)) in rows.iter().enumerate() {
        let cy = y1 - header_h - (idx as f32 + 0.5) * row_h;
        let trimmed: String = label.to_ascii_uppercase().chars().take(20).collect();
        draw_text_left(out, &trimmed, x0 + 0.014, cy, 0.0042, safe_aspect, [0.95, 0.96, 0.99, 0.98]);
        let score_txt = format!("{score}");
        // Classic Minecraft red score numbers (#FF5555)
        draw_text_right(out, &score_txt, x1 - 0.014, cy, 0.0042, safe_aspect, [1.0, 0.34, 0.34, 0.98]);
    }
}
