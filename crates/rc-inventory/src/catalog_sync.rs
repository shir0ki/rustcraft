//! Dynamic `minecraft:item` registry synchronization and 3D block-icon face resolution.
//!
//! Isolated from core `PlayerInventory` slot/vitals state so Minecraft version updates
//! (new items, renamed textures, or live `BlockRegistry` state-ID remapping) can evolve
//! independently in one focused module.

use rc_assets::VanillaAtlas;
use rc_data::items::{ItemAction, ItemCategory, ItemDef};

use crate::state::{BlockIconFaces, PlayerInventory};

impl PlayerInventory {
    pub fn find_catalog_idx(&self, item_id: &str) -> Option<usize> {
        self.catalog_id_index
            .get(item_id)
            .copied()
            .or_else(|| self.catalog.iter().position(|d| d.id == item_id))
    }

    /// Sync the full `minecraft:item` registry (from local JAR or server handshake), dynamically
    /// registering every vanilla item into `self.catalog` with real textures and block-placement
    /// actions so protocol IDs never fall back to `catalog[0]` (Stone).
    pub fn sync_item_registry(
        &mut self,
        names: Vec<String>,
        atlas: Option<&VanillaAtlas>,
        registry: Option<&rc_world::BlockRegistry>,
    ) {
        if names.is_empty() {
            return;
        }
        self.item_registry_names = names;
        self.protocol_to_catalog = Vec::with_capacity(self.item_registry_names.len());
        let block_name_index = registry.map(|reg| reg.build_name_index());
        let mut added_any = false;
        for reg_name in &self.item_registry_names {
            let short = reg_name
                .strip_prefix("minecraft:")
                .unwrap_or(reg_name.as_str());
            if short.is_empty() || short == "air" {
                self.protocol_to_catalog.push(None);
                continue;
            }
            if let Some(&idx) = self.catalog_id_index.get(short) {
                // Remap legacy static BlockStateId constants on built-in catalog items to the live
                // 26.4.1 BlockRegistry state ID so dropped items & placed blocks never alias
                // unrelated blocks (e.g., static DIRT=2 -> Granite, OAK_LOG=5 -> Diorite, CRAFTING_TABLE=17 -> Oak Planks).
                if let Some(bs) = block_name_index.as_ref().and_then(|m| m.get(short).copied()) {
                    if matches!(self.catalog[idx].action, ItemAction::PlaceBlock(_))
                        && self.catalog[idx].action != ItemAction::PlaceBlock(bs)
                    {
                        self.catalog[idx].action = ItemAction::PlaceBlock(bs);
                        added_any = true;
                    }
                }
                self.protocol_to_catalog.push(Some(idx));
                continue;
            }
            let block_state = block_name_index
                .as_ref()
                .and_then(|idx| idx.get(short).copied());
            let has_item_tex = atlas.is_some_and(|a| {
                a.tile_index.contains_key(&format!("item/{short}"))
            });
            let has_block_tex = atlas.is_some_and(|a| {
                a.block_models.contains_key(short)
                    || a.tile_index.contains_key(&format!("block/{short}"))
            });
            let def = rc_data::items::build_dynamic_item_def(
                short,
                block_state,
                has_item_tex,
                has_block_tex,
            );
            let idx = self.catalog.len();
            self.catalog.push(def);
            self.catalog_id_index.insert(short.to_owned(), idx);
            self.protocol_to_catalog.push(Some(idx));
            added_any = true;
        }
        if added_any || self.resolved_tiles.len() != self.catalog.len() {
            self.resolve_catalog_tiles_and_faces(atlas, registry);
        }
    }

    pub(crate) fn resolve_catalog_tiles_and_faces(
        &mut self,
        atlas: Option<&VanillaAtlas>,
        registry: Option<&rc_world::BlockRegistry>,
    ) {
        if let Some(reg) = registry {
            let block_name_index = reg.build_name_index();
            for item in &mut self.catalog {
                if matches!(item.action, ItemAction::PlaceBlock(_)) {
                    if let Some(&bs) = block_name_index.get(item.id) {
                        item.action = ItemAction::PlaceBlock(bs);
                    }
                }
            }
        }
        if let Some(atlas) = atlas {
            self.resolved_tiles = self
                .catalog
                .iter()
                .map(|item| {
                    atlas
                        .tile_index
                        .get(item.texture_key)
                        .copied()
                        .or_else(|| {
                            atlas
                                .block_models
                                .get(item.id)
                                .and_then(|m| m.side.as_deref().or(m.top.as_deref()))
                                .and_then(|k| atlas.tile_index.get(k).copied())
                        })
                        .or_else(|| {
                            atlas
                                .tile_index
                                .get(&format!("item/{}", item.id))
                                .copied()
                        })
                        .or_else(|| {
                            atlas
                                .tile_index
                                .get(&format!("block/{}", item.id))
                                .copied()
                        })
                        .or_else(|| match (registry, item.action) {
                            (Some(reg), ItemAction::PlaceBlock(b)) => {
                                reg.get(b).face_tiles.map(|ft| ft[4] as u32)
                            }
                            _ => None,
                        })
                        .unwrap_or(atlas.core.stone)
                })
                .collect();
        } else {
            self.resolved_tiles.resize(self.catalog.len(), 0);
        }
        self.block_icon_faces = Self::build_block_icon_faces(
            &self.catalog,
            &self.resolved_tiles,
            atlas,
            registry,
        );
    }

    pub(crate) fn build_block_icon_faces(
        catalog: &[ItemDef],
        resolved_tiles: &[u32],
        atlas: Option<&VanillaAtlas>,
        registry: Option<&rc_world::BlockRegistry>,
    ) -> Vec<Option<BlockIconFaces>> {
        let lookup = |key: &str, fallback: u32| -> u32 {
            atlas
                .and_then(|a| a.tile_index.get(key).copied())
                .unwrap_or(fallback)
        };
        let has_real_tex = |key: &str| -> bool {
            atlas
                .map(|a| a.tile_index.contains_key(key))
                .unwrap_or(false)
        };

        catalog
            .iter()
            .enumerate()
            .map(|(i, item)| {
                if item.category != ItemCategory::Blocks {
                    return None;
                }
                let def_tile = resolved_tiles.get(i).copied().unwrap_or(0);
                let real = has_real_tex(item.texture_key);
                let base_tint = if real { [1.0, 1.0, 1.0] } else { item.tint };

                // Single Source of Truth: derive 2D-vs-3D shape, per-face tiles, tint, and height
                // directly from BlockRegistry whenever this item places a block.
                if let (Some(reg), ItemAction::PlaceBlock(block_id)) = (registry, item.action) {
                    let props = reg.get(block_id);
                    if matches!(
                        props.shape,
                        rc_world::BlockShape::Torch
                            | rc_world::BlockShape::CrossPlant
                            | rc_world::BlockShape::RedstoneWire
                            | rc_world::BlockShape::Door
                    ) {
                        return None;
                    }
                    // Special multi-part bed item texture when available
                    if item.id == "red_bed" && has_real_tex("block/red_bed_head_up") {
                        return Some(BlockIconFaces {
                            top_tile: lookup("block/red_bed_head_up", def_tile),
                            top_tint: [1.0, 1.0, 1.0],
                            left_tile: lookup("block/red_bed_head_west", def_tile),
                            right_tile: lookup("block/red_bed_foot_south", def_tile),
                            side_tint: [1.0, 1.0, 1.0],
                            height_ratio: 0.56,
                            gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv("red_bed")),
                        });
                    }
                    let (top_tile, left_tile, right_tile) = if let Some(ft) = props.face_tiles {
                        // face_tiles order: [+X, -X, +Y, -Y, +Z (front), -Z]
                        (ft[2] as u32, ft[4] as u32, ft[0] as u32)
                    } else {
                        (def_tile, def_tile, def_tile)
                    };
                    let (top_tint, side_tint) = match props.tint {
                        rc_world::BlockTint::Grass => ([0.49, 0.78, 0.30], [1.0, 1.0, 1.0]),
                        rc_world::BlockTint::Foliage => ([0.42, 0.74, 0.28], [0.42, 0.74, 0.28]),
                        _ => (base_tint, base_tint),
                    };
                    let height_ratio = match props.shape {
                        rc_world::BlockShape::Bed => 0.56,
                        rc_world::BlockShape::SlabBottom => {
                            if item.id == "enchanting_table" {
                                0.75
                            } else {
                                0.50
                            }
                        }
                        _ => 1.0,
                    };
                    return Some(BlockIconFaces {
                        top_tile,
                        top_tint,
                        left_tile,
                        right_tile,
                        side_tint,
                        height_ratio,
                        gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv(item.id)),
                    });
                }

                // Fallback before atlas/registry binding (unit tests / headless)
                if matches!(
                    item.id,
                    "torch"
                        | "tall_grass"
                        | "poppy"
                        | "redstone_torch"
                        | "redstone"
                        | "lever"
                        | "oak_door"
                        | "redstone_repeater"
                ) {
                    return None;
                }
                Some(BlockIconFaces {
                    top_tile: def_tile,
                    top_tint: base_tint,
                    left_tile: def_tile,
                    right_tile: def_tile,
                    side_tint: base_tint,
                    height_ratio: if item.id == "oak_slab" { 0.50 } else { 1.0 },
                    gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv(item.id)),
                })
            })
            .collect()
    }
}
