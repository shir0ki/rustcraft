//! Unified Vanilla Sidebar Scoreboard (Java Edition & Bedrock Edition).
//!
//! Tracks server objectives and scores with structured `#RRGGBB` rich text (`StyledTextSpan`),
//! sorts top-15 entries descending by score (matching Vanilla), and renders via the W61 GPU Glyph Atlas.

#![allow(dead_code)]

use std::collections::HashMap;

use rc_proto::text_component::StyledTextSpan;

use crate::renderer::HudVertex;
use crate::ui::font::{
    draw_styled_spans_fitted_centered, draw_styled_spans_fitted_left, draw_text_right, push_rect,
    styled_spans_width, text_width,
};
use crate::ui::theme::UiTheme;

#[derive(Clone, Debug)]
pub struct ScoreObjective {
    pub display_name: String,
    pub display_spans: Vec<StyledTextSpan>,
    /// `owner_key -> (plain_label, styled_spans, score)`
    pub scores: HashMap<String, (String, Vec<StyledTextSpan>, i32)>,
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
        let spans = crate::i18n::flatten_text_or_component(&display_name, None);
        self.upsert_objective_styled(name, display_name, spans);
    }

    pub fn upsert_objective_styled(
        &mut self,
        name: String,
        display_name: String,
        display_spans: Vec<StyledTextSpan>,
    ) {
        self.objectives
            .entry(name)
            .and_modify(|o| {
                o.display_name = display_name.clone();
                o.display_spans = display_spans.clone();
            })
            .or_insert_with(|| ScoreObjective {
                display_name,
                display_spans,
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
        self.objectives
            .get(obj_name)?
            .scores
            .get(owner)
            .map(|(_, _, s)| *s)
    }

    pub fn below_name_label(&self, owner: &str) -> Option<String> {
        let obj_name = self.below_name_objective.as_deref()?;
        let obj = self.objectives.get(obj_name)?;
        let (_, _, score) = obj.scores.get(owner)?;
        Some(format!("{score} {}", obj.display_name))
    }

    pub fn set_score(&mut self, objective: &str, owner: String, label: Option<String>, score: i32) {
        let display = label
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| owner.clone());
        let spans = crate::i18n::flatten_text_or_component(&display, None);
        self.set_score_styled(objective, owner, Some(display), spans, score);
    }

    pub fn set_score_styled(
        &mut self,
        objective: &str,
        owner: String,
        label: Option<String>,
        label_spans: Vec<StyledTextSpan>,
        score: i32,
    ) {
        let obj = self
            .objectives
            .entry(objective.to_owned())
            .or_insert_with(|| ScoreObjective {
                display_name: objective.to_owned(),
                display_spans: crate::i18n::flatten_text_or_component(objective, None),
                scores: HashMap::new(),
            });
        let display = label
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| owner.clone());
        let spans = if label_spans.is_empty() {
            crate::i18n::flatten_text_or_component(&display, None)
        } else {
            label_spans
        };
        obj.scores.insert(owner, (display, spans, score));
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

/// Render the Vanilla right-center Sidebar Scoreboard (up to 15 sorted rich-text lines).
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
    let mut rows: Vec<(&str, &[StyledTextSpan], i32)> = obj
        .scores
        .values()
        .map(|(label, spans, score)| (label.as_str(), spans.as_slice(), *score))
        .collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    rows.truncate(15);

    let title_px = 0.0046;
    let row_px = 0.0042;
    let row_h = 0.042;
    let header_h = 0.052;
    let pad_x = 0.014 / safe_aspect;

    let mut content_w = styled_spans_width(&obj.display_spans, title_px, safe_aspect);
    for (_, spans, score) in &rows {
        let lw = styled_spans_width(spans, row_px, safe_aspect);
        let sw = text_width(&format!("{score}"), row_px, safe_aspect);
        content_w = content_w.max(lw + sw + 0.042 / safe_aspect);
    }
    let panel_w = (content_w + pad_x * 2.5)
        .clamp(0.32 / safe_aspect, 0.78 / safe_aspect)
        .min(0.68);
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

    draw_styled_spans_fitted_centered(
        out,
        &obj.display_spans,
        (x0 + x1) * 0.5,
        y1 - header_h * 0.5,
        (panel_w - pad_x * 1.6).max(0.08),
        title_px,
        safe_aspect,
        1.0,
    );

    for (idx, (_, spans, score)) in rows.iter().enumerate() {
        let cy = y1 - header_h - (idx as f32 + 0.5) * row_h;
        let score_txt = format!("{score}");
        let score_w = text_width(&score_txt, row_px, safe_aspect);
        let max_label_w = (panel_w - pad_x * 2.4 - score_w - 0.018 / safe_aspect).max(0.06);
        draw_styled_spans_fitted_left(
            out,
            spans,
            x0 + pad_x,
            cy,
            max_label_w,
            row_px,
            safe_aspect,
            0.98,
        );
        // Classic Minecraft red score numbers (#FF5555)
        draw_text_right(
            out,
            &score_txt,
            x1 - pad_x,
            cy,
            row_px,
            safe_aspect,
            [1.0, 0.34, 0.34, 0.98],
        );
    }
}
