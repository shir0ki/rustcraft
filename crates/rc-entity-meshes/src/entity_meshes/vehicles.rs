//! Vehicle entity 3D mesh builders (Boats, Bamboo Rafts, Minecarts).

use glam::Vec3;

use crate::types::{EntityKind, EntityVertex};

use super::{EntityAtlasLookup, push_entity_box, push_entity_box_ex};

/// Resolve `(texture_key, is_raft, has_chest, fallback_wood_rgb)` for a boat/raft `EntityKind`.
fn boat_variant_spec(kind: EntityKind) -> (&'static str, bool, bool, [f32; 3]) {
    match kind {
        EntityKind::AcaciaBoat => ("entity/boat/acacia", false, false, [0.66, 0.35, 0.20]),
        EntityKind::AcaciaChestBoat => ("entity/chest_boat/acacia", false, true, [0.66, 0.35, 0.20]),
        EntityKind::BambooRaft => ("entity/boat/bamboo", true, false, [0.76, 0.67, 0.31]),
        EntityKind::BambooChestRaft => ("entity/chest_boat/bamboo", true, true, [0.76, 0.67, 0.31]),
        EntityKind::BirchBoat => ("entity/boat/birch", false, false, [0.78, 0.72, 0.49]),
        EntityKind::BirchChestBoat => ("entity/chest_boat/birch", false, true, [0.78, 0.72, 0.49]),
        EntityKind::CherryBoat => ("entity/boat/cherry", false, false, [0.89, 0.70, 0.68]),
        EntityKind::CherryChestBoat => ("entity/chest_boat/cherry", false, true, [0.89, 0.70, 0.68]),
        EntityKind::DarkOakBoat => ("entity/boat/dark_oak", false, false, [0.27, 0.17, 0.09]),
        EntityKind::DarkOakChestBoat => (
            "entity/chest_boat/dark_oak",
            false,
            true,
            [0.27, 0.17, 0.09],
        ),
        EntityKind::JungleBoat => ("entity/boat/jungle", false, false, [0.62, 0.45, 0.32]),
        EntityKind::JungleChestBoat => ("entity/chest_boat/jungle", false, true, [0.62, 0.45, 0.32]),
        EntityKind::MangroveBoat => ("entity/boat/mangrove", false, false, [0.47, 0.21, 0.19]),
        EntityKind::MangroveChestBoat => (
            "entity/chest_boat/mangrove",
            false,
            true,
            [0.47, 0.21, 0.19],
        ),
        EntityKind::PaleOakBoat => ("entity/boat/pale_oak", false, false, [0.82, 0.80, 0.78]),
        EntityKind::PaleOakChestBoat => (
            "entity/chest_boat/pale_oak",
            false,
            true,
            [0.82, 0.80, 0.78],
        ),
        EntityKind::SpruceBoat => ("entity/boat/spruce", false, false, [0.43, 0.30, 0.18]),
        EntityKind::SpruceChestBoat => ("entity/chest_boat/spruce", false, true, [0.43, 0.30, 0.18]),
        EntityKind::OakChestBoat => ("entity/chest_boat/oak", false, true, [0.64, 0.50, 0.31]),
        _ => ("entity/boat/oak", false, false, [0.64, 0.50, 0.31]),
    }
}

/// W37: 1:1 Vanilla Boat, Chest Boat & Bamboo Raft with animated rowing paddles.
pub fn append_boat(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    yaw: f32,
    entity_type: EntityKind,
    walk_phase: f32,
    speed_xz: f32,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let (tex_key, is_raft, has_chest, fallback_rgb) = boat_variant_spec(entity_type);
    let rot_y = glam::Mat3::from_rotation_y(yaw);
    let uv_rect = entity_atlas.and_then(|a| a.uv_rect(tex_key));
    let (uvs, mode, col) = if let Some([u0, v0, u1, v1]) = uv_rect {
        ([[u0, v0, u1, v1]; 6], 3u32, [1.0; 3])
    } else {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32, fallback_rgb)
    };

    if is_raft {
        // Bamboo raft: flat bundled plank deck with subtle cross-rails
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.14, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.625, 0.125, 0.875),
            col,
            uvs,
            mode,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.28, -0.55),
            glam::Mat3::IDENTITY,
            Vec3::new(0.625, 0.03, 0.06),
            col,
            uvs,
            mode,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.28, 0.55),
            glam::Mat3::IDENTITY,
            Vec3::new(0.625, 0.03, 0.06),
            col,
            uvs,
            mode,
            0,
        );
    } else {
        // Hull bottom floor (`28×16×3` px -> half `(0.5, 0.09, 0.875)`)
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.09, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.50, 0.09, 0.875),
            col,
            uvs,
            mode,
            0,
        );
        // 4 hull side walls (front, back, left, right) forming recessed cabin
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.34, -0.82),
            glam::Mat3::IDENTITY,
            Vec3::new(0.56, 0.19, 0.06),
            col,
            uvs,
            mode,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.34, 0.82),
            glam::Mat3::IDENTITY,
            Vec3::new(0.56, 0.19, 0.06),
            col,
            uvs,
            mode,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(-0.56, 0.34, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.06, 0.19, 0.82),
            col,
            uvs,
            mode,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.56, 0.34, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.06, 0.19, 0.82),
            col,
            uvs,
            mode,
            0,
        );
    }

    // Animated left & right wooden paddles swinging with movement speed
    let row_amp = (speed_xz * 0.25).clamp(0.10, 0.65);
    let paddle_swing = (walk_phase * 2.2).sin() * row_amp;
    let paddle_col = if is_raft {
        [0.76, 0.67, 0.31]
    } else {
        fallback_rgb
    };
    for side in [-1.0_f32, 1.0_f32] {
        let p_rot = glam::Mat3::from_rotation_y(side * (0.28 + paddle_swing))
            * glam::Mat3::from_rotation_z(side * 0.52);
        // Shaft
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(side * 0.78, 0.42, 0.12),
            p_rot,
            Vec3::new(0.38, 0.03, 0.03),
            paddle_col,
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
        // Blade
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(side * 1.12, 0.24, 0.12),
            p_rot,
            Vec3::new(0.14, 0.08, 0.015),
            paddle_col,
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
    }

    // Rear cargo chest for `*_chest_boat` / `bamboo_chest_raft`
    if has_chest {
        let chest_rect = entity_atlas.and_then(|a| a.uv_rect("entity/chest/normal"));
        let (c_uvs, c_mode, c_col) = if let Some([u0, v0, u1, v1]) = chest_rect {
            ([[u0, v0, u1, v1]; 6], 3u32, [1.0; 3])
        } else {
            ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32, [0.64, 0.44, 0.18])
        };
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.44, -0.36),
            glam::Mat3::IDENTITY,
            Vec3::new(0.28, 0.28, 0.28),
            c_col,
            c_uvs,
            c_mode,
            0,
        );
        // Silver latch
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.46, -0.07),
            Vec3::new(0.04, 0.07, 0.025),
            0.0,
            [0.80, 0.82, 0.84],
        );
    }
}

/// W37: 1:1 Vanilla Minecart family (`minecart.png` + nested Chest / Furnace / Hopper / TNT)
/// with smoothly interpolated slope pitch (`slope_pitch`).
pub fn append_minecart(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    yaw: f32,
    slope_pitch: f32,
    entity_type: EntityKind,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let basis = glam::Mat3::from_rotation_y(yaw) * glam::Mat3::from_rotation_x(-slope_pitch);
    let cart_rect = entity_atlas.and_then(|a| a.uv_rect("entity/minecart/minecart"));
    let (uvs, mode, col) = if let Some([u0, v0, u1, v1]) = cart_rect {
        ([[u0, v0, u1, v1]; 6], 3u32, [1.0; 3])
    } else {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32, [0.46, 0.47, 0.50])
    };
    let dark_iron = [0.24, 0.25, 0.28];

    // Metal floor plate (`20×16` px => half `(0.50, 0.05, 0.625)`)
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(0.0, 0.14, 0.0),
        glam::Mat3::IDENTITY,
        Vec3::new(0.50, 0.05, 0.625),
        col,
        uvs,
        mode,
        0,
    );
    // 4 outer/inner hull walls
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(0.0, 0.40, -0.57),
        glam::Mat3::IDENTITY,
        Vec3::new(0.50, 0.25, 0.055),
        col,
        uvs,
        mode,
        0,
    );
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(0.0, 0.40, 0.57),
        glam::Mat3::IDENTITY,
        Vec3::new(0.50, 0.25, 0.055),
        col,
        uvs,
        mode,
        0,
    );
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(-0.45, 0.40, 0.0),
        glam::Mat3::IDENTITY,
        Vec3::new(0.055, 0.25, 0.52),
        col,
        uvs,
        mode,
        0,
    );
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(0.45, 0.40, 0.0),
        glam::Mat3::IDENTITY,
        Vec3::new(0.055, 0.25, 0.52),
        col,
        uvs,
        mode,
        0,
    );
    // Dark inner floor liner for depth
    push_entity_box(
        out,
        origin,
        basis,
        Vec3::new(0.0, 0.195, 0.0),
        Vec3::new(0.40, 0.01, 0.52),
        0.0,
        dark_iron,
    );

    // 4 flanged rail wheels underneath
    for (wx, wz) in [(-0.42, -0.40), (0.42, -0.40), (-0.42, 0.40), (0.42, 0.40)] {
        push_entity_box(
            out,
            origin,
            basis,
            Vec3::new(wx, 0.06, wz),
            Vec3::new(0.06, 0.06, 0.09),
            0.0,
            dark_iron,
        );
    }

    // Nested 3D cargo block by minecart variant
    let cargo_center = Vec3::new(0.0, 0.46, 0.0);
    match entity_type {
        EntityKind::ChestMinecart => {
            // Chest Minecart
            let chest_rect = entity_atlas.and_then(|a| a.uv_rect("entity/chest/normal"));
            let (c_uvs, c_mode, c_col) = if let Some([u0, v0, u1, v1]) = chest_rect {
                ([[u0, v0, u1, v1]; 6], 3u32, [1.0; 3])
            } else {
                ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32, [0.64, 0.44, 0.18])
            };
            push_entity_box_ex(
                out,
                origin,
                basis,
                cargo_center,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.32),
                c_col,
                c_uvs,
                c_mode,
                0,
            );
            push_entity_box(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.48, 0.33),
                Vec3::new(0.04, 0.08, 0.025),
                0.0,
                [0.80, 0.82, 0.84],
            );
        }
        EntityKind::FurnaceMinecart => {
            // Furnace Minecart
            push_entity_box(
                out,
                origin,
                basis,
                cargo_center,
                Vec3::splat(0.34),
                0.0,
                [0.48, 0.48, 0.50],
            );
            push_entity_box(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.40, 0.35),
                Vec3::new(0.18, 0.12, 0.02),
                0.0,
                [0.16, 0.14, 0.13],
            );
        }
        EntityKind::HopperMinecart => {
            // Hopper Minecart
            push_entity_box(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.58, 0.0),
                Vec3::new(0.38, 0.14, 0.38),
                0.0,
                [0.34, 0.35, 0.38],
            );
            push_entity_box(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.40, 0.0),
                Vec3::new(0.24, 0.12, 0.24),
                0.0,
                [0.26, 0.27, 0.30],
            );
        }
        EntityKind::TntMinecart => {
            // TNT Minecart
            push_entity_box(
                out,
                origin,
                basis,
                cargo_center,
                Vec3::splat(0.34),
                0.0,
                [0.84, 0.18, 0.15],
            );
            push_entity_box(
                out,
                origin,
                basis,
                cargo_center,
                Vec3::new(0.345, 0.10, 0.345),
                0.0,
                [0.92, 0.90, 0.86],
            );
        }
        _ => {}
    }
}
