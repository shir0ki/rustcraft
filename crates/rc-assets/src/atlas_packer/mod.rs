//! 2D block/item atlas packing, Minecraft JAR extraction, model JSON parsing & resource-pack stacking.

mod frame_decode;
mod model_json;
mod pack_stack;
mod packer;

#[allow(unused_imports)]
pub(super) use frame_decode::{blit_tile, decode_all_16x16_frames};
pub use model_json::parse_item_model_def_json;
#[allow(unused_imports)]
pub(super) use model_json::{parse_block_model_json, parse_blockstate_primary_model};
pub use pack_stack::{
    ScannedResourcePack, VANILLA_26_4_1_PACK_FORMAT, build_resource_pack_stack,
    read_pack_asset_bytes, scan_resource_packs_dir, validate_server_pack_zip,
};
pub use packer::{
    load_vanilla_atlas, load_vanilla_atlas_strict, load_vanilla_atlas_with_packs,
    load_vanilla_atlas_with_packs_and_jar, load_vanilla_atlas_with_progress,
    load_vanilla_panorama_from_stack,
};
