#![allow(clippy::too_many_arguments, clippy::type_complexity)]
//! Zero-bloat chunk mesher emitting 16-byte high-precision packed vertices with face culling and AO.
//!
//! Layout per vertex (`[u32; 4]`, 16 bytes total, compact GPU bandwidth):
//! - `word0`:
//!   - bits  0..=9 : 10-bit fixed-point local x (`(x + 1.0) * 32.0`, range `-1.0..+17.0` -> `0..=576`, 1/32 block = 0.5 px)
//!   - bits 10..=19: 10-bit fixed-point local y
//!   - bits 20..=29: 10-bit fixed-point local z
//!   - bits 30..=31: ambient occlusion level (`0..=3`)
//! - `word1`:
//!   - bits  0..=8 : 9-bit sub-texel `u` (`0..=256`, tile `0.0..=1.0`, 1/16 pixel precision)
//!   - bits  9..=17: 9-bit sub-texel `v` (`0..=256`, tile `0.0..=1.0`, 1/16 pixel precision)
//!   - bits 18..=31: 14-bit octahedral-encoded 3D unit normal (7-bit oct_x + 7-bit oct_y in `0..=126`, exact for ±X/±Y/±Z and arbitrary rotations)
//! - `word2`:
//!   - bits  0..=15: texture atlas id (legacy core id or direct atlas tile index)
//!   - bit  16     : direct atlas tile flag (1 = direct tile index, 0 = core_tiles switch)
//!   - bits 17..=18: tint mode (0 = none, 1 = grass, 2 = foliage, 3 = water)
//!   - bits 19..=22: block light (`0..=15`)
//!   - bits 23..=26: sky light (`0..=15`)
//!   - bits 27..=31: material flags (bit 27 emissive, 28 cross_plant, 29 portal, 30 cutout, 31 foliage_wind)
//! - `word3`:
//!   - bits  0..=23: per-vertex smooth biome color RGB8 (`0xFFFFFF` default = 1.0 multiplier)
//!   - bits 24..=31: fluid flow angle / extended material flags

pub mod async_pool;
pub mod block_entity_mesh;
pub mod block_model;
pub mod blockstate;
pub mod entity_rig;
pub mod frustum;
pub mod item_model;
pub mod lighting;
pub mod non_cube;
pub use async_pool::{PriorityMeshPool, default_worker_count};
pub use block_entity_mesh::{
    BedPart, BlockEntityPart, BlockEntityQuad, BlockFace6, BlockFacing, ChestKind, SignKind,
    build_bed_mesh, build_bed_part_mesh, build_campfire_mesh, build_chest_mesh,
    build_enchanting_book_ex_mesh, build_enchanting_book_mesh, build_shulker_box_mesh,
    build_shulker_box_oriented_mesh, build_sign_mesh,
};
pub use blockstate::{
    AppliedModelRef, BlockStateDefinition, MultipartCase, MultipartCondition, WeightedModelEntry,
    hash_block_pos, parse_blockstate_json, resolve_blockstate_quads, select_weighted_model,
};
pub use entity_rig::{
    BoneId, EntityRig, EntityRigKind, ModelPartBox, PX_TO_BLOCK, RigPose, RigQuad,
    evaluate_rig_quads,
};
pub use frustum::{
    FACE_NEG_X, FACE_NEG_Y, FACE_NEG_Z, FACE_OFFSETS, FACE_POS_X, FACE_POS_Y, FACE_POS_Z,
    FaceConnectivity, FrustumPlanes, OcclusionGraphTraverser, OcclusionStats,
    SECTION_FRUSTUM_PADDING, opposite_face, sort_opaque_front_to_back,
    sort_translucent_back_to_front,
};
pub use item_model::{
    ItemDisplayKind, ItemDisplayTransform, ItemMeshQuad, ItemUseAction, ItemViewContext,
    MAX_ITEM_TEXTURE_DIM, OPAQUE_ALPHA_THRESHOLD, compute_item_display_transform,
    extrude_item_texture_rgba,
};

pub mod biome_tint;
pub mod fluid;
pub mod model_emitter;
pub mod section_builder;
pub mod vertex;

pub use model_emitter::{emit_resolved_model_quads, mojang_plant_xz_offset};
pub use section_builder::{
    MeshStats, SectionMesh, is_bed_block_entity_name, is_chest_block_entity_name,
    is_dynamic_block_entity_only_name, is_landmark_block_entity_name,
    is_shulker_box_block_entity_name, is_sign_block_entity_name, mesh_section,
    mesh_section_with_light_sampler, mesh_section_with_stats,
};
pub use vertex::*;
