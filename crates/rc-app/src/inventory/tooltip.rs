//! Rich-text item tooltip component builders and multi-layer item icon resolution.

use super::state::{ItemIconLayers, ItemStack, PlayerInventory};

/// F25 (v105): Returns true if `item_id` is a vanilla or dyed Bundle (`bundle`, `*_bundle`).
#[inline]
pub fn is_bundle_item_id(item_id: &str) -> bool {
    let bare = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    bare == "bundle" || bare.ends_with("_bundle")
}

/// F25 (v105): One miniature icon entry displayed inside a hovered Bundle tooltip grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleTooltipEntry {
    pub item_id: String,
    pub catalog_idx: Option<usize>,
    pub count: u8,
    pub selected: bool,
}

/// F25 (v105): Structured hovered Bundle tooltip model (weighted capacity + icon grid + selection).
#[derive(Clone, Debug, PartialEq)]
pub struct BundleTooltipPreview {
    pub weight: u8,
    pub max_weight: u8,
    pub fill_ratio: f32,
    pub is_full: bool,
    pub entries: Vec<BundleTooltipEntry>,
    pub total_items: usize,
    pub overflow_count: usize,
    pub selected_idx: Option<usize>,
}

impl BundleTooltipPreview {
    pub fn capacity_label(&self) -> String {
        if self.weight == 0 {
            "Empty".to_owned()
        } else if self.is_full {
            "Full".to_owned()
        } else {
            format!("{}/{}", self.weight, self.max_weight)
        }
    }
}

impl PlayerInventory {
    /// Assemble full `ItemDisplayComponents` for a slot's `ItemStack`, merging decoded network
    /// components with catalog item ID, local survival durability fallback, and bundle contents.
    pub fn build_stack_display_components(
        &self,
        stack: &ItemStack,
        fallback_durability: Option<f32>,
        show_advanced_id: bool,
    ) -> rc_proto::item_components::ItemDisplayComponents {
        let mut comps = stack.components.clone().unwrap_or_default();
        if comps.item_id.trim().is_empty() {
            if let Some(def) = self.catalog.get(stack.catalog_idx) {
                comps.item_id = def.id.to_owned();
            }
        }
        if (comps.damage.is_none() || comps.max_damage.is_none())
            && let Some(raw_frac) = fallback_durability
        {
            let frac = raw_frac.clamp(0.0, 1.0);
            if frac < 0.999 {
                let max_d = 1000;
                let dmg = ((1.0 - frac) * max_d as f32).round() as i32;
                comps.max_damage = Some(max_d);
                comps.damage = Some(dmg.max(1));
            }
        }
        if is_bundle_item_id(&comps.item_id)
            && comps.container.is_empty()
            && !self.bundle_contents.items.is_empty()
        {
            comps.container = self.bundle_contents.items.clone();
        }
        comps.show_advanced_id = show_advanced_id;
        comps
    }

    /// W65: Resolve Vanilla two-layer (`layer0` + `layer1`) item textures & tints:
    /// - Potions / Splash / Lingering: tinted `potion_overlay` + untinted glass bottle
    /// - Tipped Arrow: tinted `tipped_arrow_head` + untinted `tipped_arrow_base`
    /// - Leather Armor: dyed `leather_*` + untinted `leather_*_overlay` stitching
    /// - Firework Star: untinted `firework_star` + tinted `firework_star_overlay`
    pub fn item_icon_layers(
        &self,
        catalog_idx: usize,
        components: Option<&rc_proto::item_components::ItemDisplayComponents>,
    ) -> ItemIconLayers {
        let rgb_f32 = |rgb: u32| -> [f32; 3] {
            [
                ((rgb >> 16) & 0xFF) as f32 / 255.0,
                ((rgb >> 8) & 0xFF) as f32 / 255.0,
                (rgb & 0xFF) as f32 / 255.0,
            ]
        };
        let base_tile = self.tile_for_catalog(catalog_idx);
        let default_tint = self.icon_tint(catalog_idx);
        let Some(def) = self.catalog.get(catalog_idx) else {
            return ItemIconLayers {
                layer0_tile: base_tile,
                layer0_tint: default_tint,
                layer1: None,
            };
        };
        let id = def.id;

        // 1. Potions (regular, splash, lingering, and catalog preset potions)
        if id == "potion"
            || id == "splash_potion"
            || id == "lingering_potion"
            || id.starts_with("potion_")
        {
            let potion_tint = components
                .and_then(|c| c.potion_color)
                .map(rgb_f32)
                .unwrap_or_else(|| match id {
                    "potion_healing" => rgb_f32(0xF82423),
                    "potion_speed" | "potion_swiftness" | "potion_swiftness_extended" => {
                        rgb_f32(0x33EBFF)
                    }
                    "potion_night_vision" | "potion_night_vision_extended" => rgb_f32(0x1F1FA1),
                    "potion_strength" => rgb_f32(0x6E2A8C),
                    "potion_fire_res" | "potion_fire_res_extended" => rgb_f32(0xFF9900),
                    "potion_regen" => rgb_f32(0xCD5CAB),
                    "potion_weakness" | "potion_weakness_extended" => rgb_f32(0x484D48),
                    _ => {
                        if default_tint != [1.0, 1.0, 1.0] {
                            default_tint
                        } else {
                            rgb_f32(0x385DC6)
                        }
                    }
                });
            let bottle_tile = if id == "splash_potion" {
                self.hud_sprites.splash_potion_bottle.unwrap_or(base_tile)
            } else if id == "lingering_potion" {
                self.hud_sprites
                    .lingering_potion_bottle
                    .unwrap_or(base_tile)
            } else {
                self.hud_sprites.potion_bottle.unwrap_or(base_tile)
            };
            if let Some(ov) = self.hud_sprites.potion_overlay {
                return ItemIconLayers {
                    layer0_tile: ov,
                    layer0_tint: potion_tint,
                    layer1: Some((bottle_tile, [1.0, 1.0, 1.0])),
                };
            }
            return ItemIconLayers {
                layer0_tile: bottle_tile,
                layer0_tint: potion_tint,
                layer1: None,
            };
        }

        // 2. Tipped Arrow (`tipped_arrow_head` tinted + `tipped_arrow_base` untinted)
        if id == "tipped_arrow" {
            let arrow_tint = components
                .and_then(|c| c.potion_color)
                .map(rgb_f32)
                .unwrap_or_else(|| rgb_f32(0xF82423));
            if let (Some(head), Some(base)) = (
                self.hud_sprites.tipped_arrow_head,
                self.hud_sprites.tipped_arrow_base,
            ) {
                return ItemIconLayers {
                    layer0_tile: head,
                    layer0_tint: arrow_tint,
                    layer1: Some((base, [1.0, 1.0, 1.0])),
                };
            }
        }

        // 3. Dyed Leather Armor (`leather_*` dyed + `leather_*_overlay` untinted stitching)
        let leather_slot = match id {
            "leather_helmet" => Some(0usize),
            "leather_chestplate" => Some(1),
            "leather_leggings" => Some(2),
            "leather_boots" => Some(3),
            _ => None,
        };
        if let Some(slot_i) = leather_slot {
            let dye_tint = components
                .and_then(|c| c.dyed_color)
                .map(rgb_f32)
                .unwrap_or_else(|| rgb_f32(0xA06540)); // Vanilla default leather brown
            return ItemIconLayers {
                layer0_tile: base_tile,
                layer0_tint: dye_tint,
                layer1: self.hud_sprites.leather_overlays[slot_i].map(|ov| (ov, [1.0, 1.0, 1.0])),
            };
        }

        // 4. Firework Star (`firework_star` base + tinted `firework_star_overlay`)
        if id == "firework_star" {
            let star_tint = components
                .and_then(|c| c.dyed_color)
                .map(rgb_f32)
                .unwrap_or_else(|| rgb_f32(0x8A8A8A));
            return ItemIconLayers {
                layer0_tile: base_tile,
                layer0_tint: [1.0, 1.0, 1.0],
                layer1: self
                    .hud_sprites
                    .firework_star_overlay
                    .map(|ov| (ov, star_tint)),
            };
        }

        ItemIconLayers {
            layer0_tile: base_tile,
            layer0_tint: default_tint,
            layer1: None,
        }
    }

    /// F25 (v105): Compute Vanilla 1.21.2+ bundle weight in 1/64ths for a nested stack
    /// (`max_stack == 1` -> 64, `max_stack == 16` -> 4 per item, `max_stack == 64` -> 1 per item).
    pub fn bundle_item_weight_in_64(&self, item_id: &str, count: u8) -> u8 {
        let max_stack = self
            .resolve_catalog_idx(item_id)
            .and_then(|idx| self.catalog.get(idx))
            .map(|d| d.max_stack.max(1))
            .unwrap_or(64);
        let per_item = (64u16 / u16::from(max_stack)).max(1);
        per_item.saturating_mul(u16::from(count)).min(64) as u8
    }

    /// F25 (v105): Build hovered Bundle capacity bar & miniature icon grid preview from components.
    pub fn build_bundle_tooltip_preview(
        &self,
        comps: &rc_proto::item_components::ItemDisplayComponents,
    ) -> Option<BundleTooltipPreview> {
        if !is_bundle_item_id(&comps.item_id) {
            return None;
        }
        let items: &[(String, u8)] = if !comps.container.is_empty() {
            &comps.container
        } else {
            &self.bundle_contents.items
        };
        let total_items = items.len();
        let selected_idx = if total_items == 0 {
            None
        } else {
            Some(self.bundle_contents.selected_idx.min(total_items - 1))
        };
        let weight = items
            .iter()
            .fold(0u8, |acc, (id, cnt)| {
                acc.saturating_add(self.bundle_item_weight_in_64(id, *cnt))
            })
            .min(64);
        let visible_cap = 12usize;
        let entries = items
            .iter()
            .take(visible_cap)
            .enumerate()
            .map(|(idx, (id, cnt))| BundleTooltipEntry {
                item_id: id.clone(),
                catalog_idx: self.resolve_catalog_idx(id),
                count: *cnt,
                selected: selected_idx == Some(idx),
            })
            .collect();
        Some(BundleTooltipPreview {
            weight,
            max_weight: 64,
            fill_ratio: (f32::from(weight) / 64.0).clamp(0.0, 1.0),
            is_full: weight >= 64,
            entries,
            total_items,
            overflow_count: total_items.saturating_sub(visible_cap),
            selected_idx,
        })
    }
}
