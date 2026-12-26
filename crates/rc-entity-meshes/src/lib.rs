//! Pure-CPU 3D entity meshes, block-entity state/meshes, chest helpers, and entity render descriptors.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod block_entities;
pub mod chest;
pub mod entity_meshes;
pub mod types;

pub use entity_meshes::*;
pub use types::{
    ActiveMapRenderInfo, CrossbowProjectile, EntityKind, EntityRenderInfo, EntityVertex,
    HandUsePose, HeldItemRenderInfo, MapMarkerInfo, OffhandRenderInfo, RangedWeaponState,
};
