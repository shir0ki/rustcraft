//! Remote player nametag caching and line-of-sight occlusion ray-stepping.

use super::{CachedNametag, FRAME_RENDER_CACHE};
use crate::*;

impl App {
    pub(super) fn collect_player_nametags(
        &self,
        nametags: &mut Vec<crate::ui::nametags::NametagEntry>,
    ) {
        nametags.clear();
        FRAME_RENDER_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.frame_seq = cache.frame_seq.wrapping_add(1);
            let frame_seq = cache.frame_seq;
            for e in self.entities.iter().filter(|e| {
                e.id != self.local_entity_id
                    && self
                        .registry_store
                        .resolve_entity_type_name(e.entity_type)
                        .is_some_and(|n| n.strip_prefix("minecraft:").unwrap_or(n) == "player")
            }) {
                let sneaking = (e.metadata_flags & 0x02) != 0;
                let key = (e.id, e.uuid);
                let (label, spans) = if let Some(p) = self.mp_hud.players.get(&e.uuid) {
                    if p.has_custom_display && !p.display_spans.is_empty() {
                        let entry = cache.nametags.entry(key).or_insert_with(|| CachedNametag {
                            raw_name: String::new(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: String::new(),
                            spans: Vec::new(),
                            last_frame: frame_seq,
                        });
                        if !entry.has_custom
                            || entry.raw_name != p.name
                            || entry.spans != p.display_spans
                        {
                            entry.raw_name.clone_from(&p.name);
                            entry.has_custom = true;
                            entry.team_formatted.clear();
                            entry.label.clone_from(&p.name);
                            entry.spans.clone_from(&p.display_spans);
                        }
                        entry.last_frame = frame_seq;
                        (entry.label.clone(), entry.spans.clone())
                    } else {
                        let formatted = self.teams.format_name(&p.name);
                        let entry = cache.nametags.entry(key).or_insert_with(|| CachedNametag {
                            raw_name: String::new(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: String::new(),
                            spans: Vec::new(),
                            last_frame: frame_seq,
                        });
                        if entry.has_custom
                            || entry.raw_name != p.name
                            || entry.team_formatted != formatted
                        {
                            entry.raw_name.clone_from(&p.name);
                            entry.has_custom = false;
                            entry.spans = crate::i18n::flatten_text_or_component(&formatted, None);
                            entry.team_formatted = formatted;
                            entry.label.clone_from(&p.name);
                        }
                        entry.last_frame = frame_seq;
                        (entry.label.clone(), entry.spans.clone())
                    }
                } else {
                    let entry = cache.nametags.entry(key).or_insert_with(|| {
                        let fallback = format!("Player #{}", e.id);
                        let sp = crate::i18n::flatten_text_or_component(&fallback, None);
                        CachedNametag {
                            raw_name: fallback.clone(),
                            has_custom: false,
                            team_formatted: String::new(),
                            label: fallback,
                            spans: sp,
                            last_frame: frame_seq,
                        }
                    });
                    entry.last_frame = frame_seq;
                    (entry.label.clone(), entry.spans.clone())
                };
                // Fast DDA-step occlusion check from camera to entity head so sneaking players hide behind walls
                let target = glam::Vec3::new(
                    e.pos[0] as f32,
                    e.pos[1] as f32 + if sneaking { 1.45 } else { 1.75 },
                    e.pos[2] as f32,
                );
                let delta = target - self.camera.pos;
                let dist = delta.length();
                let mut occluded = false;
                if dist > 1.0 && dist < 96.0 {
                    let dir = delta / dist;
                    let steps = (dist * 2.0).ceil().min(128.0) as i32;
                    for s in 1..steps {
                        let sample = self.camera.pos + dir * (s as f32 * 0.5);
                        let b = self.world.get_block(
                            sample.x.floor() as i32,
                            sample.y.floor() as i32,
                            sample.z.floor() as i32,
                        );
                        if b != rc_data::blocks::AIR && self.registry.is_opaque(b) {
                            occluded = true;
                            break;
                        }
                    }
                }
                nametags.push(crate::ui::nametags::NametagEntry {
                    world_pos: [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                    label,
                    spans,
                    sneaking,
                    occluded,
                });
            }
            if frame_seq & 0x3F == 0 {
                cache.nametags.retain(|_, v| v.last_frame == frame_seq);
            }
        });
    }
}
