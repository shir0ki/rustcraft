//! Block entity, wall art, item frame & dropped item 3D mesh builders (Chests, Beds, Signs, Banners, Beacons, Paintings, Item Frames, Dropped Items).

use glam::Vec3;

use crate::types::EntityRenderInfo;
use crate::types::EntityVertex;

use super::{
    EntityAtlasLookup, push_entity_box, push_entity_box_ex, push_entity_box_rot,
    push_entity_sprite_slice, push_uv_atlas_box,
};

pub fn append_block_entity(
    out: &mut Vec<EntityVertex>,
    be: &crate::block_entities::BlockEntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    match be {
        crate::block_entities::BlockEntityRenderInfo::Banner {
            pos,
            yaw,
            color,
            is_wall,
            sway_angle,
            patterns,
            composite_atlas_key,
        } => {
            let (pos, yaw, color, is_wall, sway_angle) =
                (*pos, *yaw, *color, *is_wall, *sway_angle);
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot = glam::Mat3::from_rotation_y(yaw);
            let wood = [0.54, 0.38, 0.22];
            // Vanilla 20x40x1 px cloth (scaled to 1.25 x 2.50 -> standard 0.625 x 1.25 half-extents in 2-block height)
            let z_off = if is_wall { -0.44 } else { 0.0 };
            let bar_y = if is_wall { 0.88 } else { 1.88 };
            if !is_wall {
                push_entity_box(
                    out,
                    base,
                    rot,
                    Vec3::new(0.0, 0.94, 0.0),
                    Vec3::new(0.0625, 0.94, 0.0625),
                    0.0,
                    wood,
                );
            }
            // Crossbar: 20x2x2 px
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(0.0, bar_y, z_off),
                Vec3::new(0.625, 0.0625, 0.0625),
                0.0,
                wood,
            );
            // Swaying 20x40x1 px flag cloth hinged at crossbar
            let cloth_h_half = 0.82;
            let cloth_w_half = 0.58;
            let cloth_center = Vec3::new(0.0, bar_y - cloth_h_half - 0.04, z_off + 0.065);
            let composite_hit = composite_atlas_key
                .as_deref()
                .filter(|k| entity_atlas.and_then(|a| a.resolve_any(&[k])).is_some());
            if let Some(comp_key) = composite_hit {
                // F22 (v102): Bind cached 64×64 multi-layer composite texture directly from EntityTextureAtlas.
                super::first_person::push_entity_box_uv64_atlas(
                    out,
                    base,
                    rot,
                    cloth_center,
                    glam::Mat3::from_rotation_x(sway_angle),
                    Vec3::new(cloth_w_half, cloth_h_half, 0.03125),
                    [1.0, 1.0, 1.0],
                    entity_atlas,
                    &[comp_key],
                    (0, 0, 20, 40, 1),
                );
            } else {
                push_entity_box(
                    out,
                    base,
                    rot,
                    cloth_center,
                    Vec3::new(cloth_w_half, cloth_h_half, 0.03125),
                    sway_angle,
                    color,
                );
            }
            // Fallback overlay when composite texture is not yet uploaded into EntityTextureAtlas
            for (li, layer) in patterns
                .iter()
                .take(if composite_hit.is_some() { 0 } else { 8 })
                .enumerate()
            {
                let pcol = crate::block_entities::sign_ink_rgb(&layer.color);
                let pat = layer
                    .pattern
                    .strip_prefix("minecraft:")
                    .unwrap_or(&layer.pattern);
                let z_lay = cloth_center.z + 0.033 + (li as f32) * 0.0025;
                match pat {
                    "stripe_center" | "cs" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay),
                            Vec3::new(cloth_w_half * 0.30, cloth_h_half * 0.96, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "stripe_middle" | "ms" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay),
                            Vec3::new(cloth_w_half * 0.96, cloth_h_half * 0.22, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "straight_cross" | "sc" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay),
                            Vec3::new(cloth_w_half * 0.28, cloth_h_half * 0.96, 0.003),
                            sway_angle,
                            pcol,
                        );
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay + 0.001),
                            Vec3::new(cloth_w_half * 0.96, cloth_h_half * 0.22, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "border" | "bo" => {
                        let t = 0.09;
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(-cloth_w_half + t, cloth_center.y, z_lay),
                            Vec3::new(t, cloth_h_half, 0.003),
                            sway_angle,
                            pcol,
                        );
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(cloth_w_half - t, cloth_center.y, z_lay),
                            Vec3::new(t, cloth_h_half, 0.003),
                            sway_angle,
                            pcol,
                        );
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y + cloth_h_half - t, z_lay),
                            Vec3::new(cloth_w_half, t, 0.003),
                            sway_angle,
                            pcol,
                        );
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y - cloth_h_half + t, z_lay),
                            Vec3::new(cloth_w_half, t, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "stripe_top" | "ts" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y + cloth_h_half * 0.72, z_lay),
                            Vec3::new(cloth_w_half * 0.96, cloth_h_half * 0.26, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "stripe_bottom" | "bs" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y - cloth_h_half * 0.72, z_lay),
                            Vec3::new(cloth_w_half * 0.96, cloth_h_half * 0.26, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    "circle" | "mc" | "creeper" | "cre" | "skull" | "sku" | "mojang" | "moj" => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay),
                            Vec3::new(cloth_w_half * 0.42, cloth_w_half * 0.42, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                    _ => {
                        push_entity_box(
                            out,
                            base,
                            rot,
                            Vec3::new(0.0, cloth_center.y, z_lay),
                            Vec3::new(cloth_w_half * 0.55, cloth_h_half * 0.45, 0.003),
                            sway_angle,
                            pcol,
                        );
                    }
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::Bell {
            pos,
            yaw,
            swing_angle,
        } => {
            let (pos, yaw, swing_angle) = (*pos, *yaw, *swing_angle);
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot = glam::Mat3::from_rotation_y(yaw);
            let stone = [0.50, 0.50, 0.52];
            let wood = [0.46, 0.32, 0.18];
            // Two stone pillars + top wooden crossbar
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(-0.42, 0.48, 0.0),
                Vec3::new(0.08, 0.48, 0.12),
                0.0,
                stone,
            );
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(0.42, 0.48, 0.0),
                Vec3::new(0.08, 0.48, 0.12),
                0.0,
                stone,
            );
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(0.0, 0.86, 0.0),
                Vec3::new(0.46, 0.06, 0.06),
                0.0,
                wood,
            );
            // Golden bell body (`entity/bell/bell_body`) swinging around crossbar with damped sinusoid
            let swing_rot = glam::Mat3::from_rotation_x(swing_angle);
            let pivot = Vec3::new(0.0, 0.84, 0.0);
            let bell_center = pivot + swing_rot * Vec3::new(0.0, -0.26, 0.0);
            let rim_center = pivot + swing_rot * Vec3::new(0.0, -0.44, 0.0);
            push_uv_atlas_box(
                out,
                base,
                rot,
                bell_center,
                swing_rot,
                Vec3::new(0.19, 0.21, 0.19),
                [1.0; 3],
                [0.94, 0.78, 0.22],
                entity_atlas,
                &["entity/bell/bell_body"],
                3,
                (32, 32),
                (0, 0, 6, 7, 6),
            );
            push_uv_atlas_box(
                out,
                base,
                rot,
                rim_center,
                swing_rot,
                Vec3::new(0.25, 0.06, 0.25),
                [1.0; 3],
                [0.84, 0.66, 0.16],
                entity_atlas,
                &["entity/bell/bell_body"],
                3,
                (32, 32),
                (0, 13, 8, 2, 8),
            );
        }
        crate::block_entities::BlockEntityRenderInfo::Beacon {
            pos,
            active,
            sky_clear,
            beam_color,
            anim_time,
        } => {
            let (pos, active, sky_clear, beam_color, anim_time) =
                (*pos, *active, *sky_clear, *beam_color, *anim_time);
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let id = glam::Mat3::IDENTITY;
            // Obsidian pedestal base (12x3x12 px)
            push_entity_box(
                out,
                base,
                id,
                Vec3::new(0.0, 0.09375, 0.0),
                Vec3::new(0.375, 0.09375, 0.375),
                0.0,
                [0.09, 0.06, 0.14],
            );
            // Glowing sea-lantern / nether-star inner core (`tex_mode = 0x20` emissive!)
            let core_v_start = out.len();
            push_entity_box(
                out,
                base,
                id,
                Vec3::new(0.0, 0.50, 0.0),
                Vec3::new(0.31, 0.31, 0.31),
                0.0,
                [0.74, 0.96, 0.98],
            );
            for v in &mut out[core_v_start..] {
                v.tex_mode = 0x20;
            }
            // Translucent outer glass casing (`tex_mode = 0x80` -> routed to translucent pass!)
            let glass_v_start = out.len();
            push_entity_box(
                out,
                base,
                id,
                Vec3::new(0.0, 0.50, 0.0),
                Vec3::new(0.495, 0.495, 0.495),
                0.0,
                [0.82, 0.92, 0.98],
            );
            for v in &mut out[glass_v_start..] {
                v.tex_mode = 0x80;
            }
            // Active + sky-clear dual-layer counter-rotating laser beam shooting up to y = 1024!
            if active && sky_clear {
                let beam_top = (1024.0 - (pos[1] as f32 + 0.8)).max(16.0);
                let beam_half_h = beam_top * 0.5;
                let beam_cy = 0.8 + beam_half_h;
                let rot_inner = glam::Mat3::from_rotation_y(anim_time * 1.45);
                let rot_outer = glam::Mat3::from_rotation_y(-anim_time * 1.05);
                // Inner high-energy white core (> 1.0 HDR luminance -> triggers Shader Bloom!)
                let inner_start = out.len();
                push_entity_box_rot(
                    out,
                    base,
                    rot_inner,
                    Vec3::new(0.0, beam_cy, 0.0),
                    glam::Mat3::IDENTITY,
                    Vec3::new(0.16, beam_half_h, 0.16),
                    [
                        (1.6 + beam_color[0] * 0.8),
                        (1.6 + beam_color[1] * 0.8),
                        (1.7 + beam_color[2] * 0.8),
                    ],
                );
                for v in &mut out[inner_start..] {
                    v.tex_mode = 0x20;
                }
                // Outer stained-glass tinted translucent square sleeve (`tex_mode = 0xA0` = emissive + translucent!)
                let outer_start = out.len();
                push_entity_box_rot(
                    out,
                    base,
                    rot_outer,
                    Vec3::new(0.0, beam_cy, 0.0),
                    glam::Mat3::IDENTITY,
                    Vec3::new(0.26, beam_half_h, 0.26),
                    [
                        beam_color[0] * 1.45,
                        beam_color[1] * 1.45,
                        beam_color[2] * 1.45,
                    ],
                );
                for v in &mut out[outer_start..] {
                    v.tex_mode = 0xA0;
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::Conduit {
            pos,
            active,
            spin_phase,
        } => {
            let (pos, active, spin_phase) = (*pos, *active, *spin_phase);
            let base = Vec3::new(
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.5,
                pos[2] as f32 + 0.5,
            );
            let bob = (spin_phase * 1.4).sin() * 0.08;
            let cage_rot = glam::Mat3::from_rotation_y(spin_phase)
                * glam::Mat3::from_rotation_x(spin_phase * 0.65);
            push_uv_atlas_box(
                out,
                base,
                glam::Mat3::IDENTITY,
                Vec3::new(0.0, bob, 0.0),
                cage_rot,
                Vec3::splat(0.24),
                [1.0; 3],
                [0.76, 0.68, 0.56],
                entity_atlas,
                &["entity/conduit/cage", "entity/conduit/base"],
                3,
                (32, 16),
                (0, 0, 8, 8, 8),
            );
            // Glowing Heart of the Sea eye
            let eye_start = out.len();
            let eye_rot = glam::Mat3::from_rotation_y(-spin_phase * 1.6);
            let eye_col = if active {
                [0.35, 1.35, 1.45]
            } else {
                [0.22, 0.68, 0.76]
            };
            push_entity_box_rot(
                out,
                base,
                glam::Mat3::IDENTITY,
                Vec3::new(0.0, bob, 0.0),
                eye_rot,
                Vec3::splat(0.125),
                eye_col,
            );
            for v in &mut out[eye_start..] {
                v.tex_mode = 0x20;
            }
        }
        crate::block_entities::BlockEntityRenderInfo::Head {
            pos,
            kind,
            yaw,
            is_wall,
        } => {
            let (pos, kind, yaw, is_wall) = (*pos, *kind, *yaw, *is_wall);
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot = glam::Mat3::from_rotation_y(yaw);
            let center = if is_wall {
                Vec3::new(0.0, 0.50, -0.25)
            } else {
                Vec3::new(0.0, 0.25, 0.0)
            };
            let half = if kind == crate::block_entities::HeadKind::Dragon {
                Vec3::new(0.32, 0.30, 0.34)
            } else {
                Vec3::splat(0.25)
            };
            let tex_dims = match kind {
                crate::block_entities::HeadKind::Skeleton
                | crate::block_entities::HeadKind::WitherSkeleton
                | crate::block_entities::HeadKind::Creeper => (64, 32),
                crate::block_entities::HeadKind::Dragon => (256, 256),
                _ => (64, 64),
            };
            push_uv_atlas_box(
                out,
                base,
                rot,
                center,
                glam::Mat3::IDENTITY,
                half,
                [1.0; 3],
                kind.fallback_rgb(),
                entity_atlas,
                kind.atlas_keys(),
                3,
                tex_dims,
                (0, 0, 8, 8, 8),
            );
            if kind == crate::block_entities::HeadKind::Dragon {
                push_entity_box(
                    out,
                    base,
                    rot,
                    center + Vec3::new(0.0, -0.06, 0.42),
                    Vec3::new(0.20, 0.14, 0.22),
                    0.0,
                    [0.16, 0.14, 0.18],
                );
            }
        }
        crate::block_entities::BlockEntityRenderInfo::DecoratedPot { pos, yaw } => {
            let (pos, yaw) = (*pos, *yaw);
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot = glam::Mat3::from_rotation_y(yaw);
            let clay = [0.64, 0.34, 0.24];
            // Wide 14x16x14 px pot belly
            push_uv_atlas_box(
                out,
                base,
                rot,
                Vec3::new(0.0, 0.50, 0.0),
                glam::Mat3::IDENTITY,
                Vec3::new(0.4375, 0.50, 0.4375),
                [1.0; 3],
                clay,
                entity_atlas,
                &[
                    "entity/decorated_pot/decorated_pot_side",
                    "entity/decorated_pot/decorated_pot_base",
                ],
                3,
                (16, 16),
                (0, 0, 14, 16, 14),
            );
            // Narrow 6x2x6 px neck collar + 8x3x8 px flared rim
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(0.0, 1.03, 0.0),
                Vec3::new(0.1875, 0.0625, 0.1875),
                0.0,
                [0.54, 0.28, 0.20],
            );
            push_entity_box(
                out,
                base,
                rot,
                Vec3::new(0.0, 1.15, 0.0),
                Vec3::new(0.25, 0.09375, 0.25),
                0.0,
                [0.62, 0.32, 0.22],
            );
        }
        crate::block_entities::BlockEntityRenderInfo::ChestLid {
            pos,
            yaw,
            lid_angle_rad,
            variant,
            join,
            is_copper,
        } => {
            let (pos, yaw, lid_angle_rad, variant, join, is_copper) =
                (*pos, *yaw, *lid_angle_rad, *variant, *join, *is_copper);
            use crate::block_entities::ChestVariant;
            use rc_mesh::block_entity_mesh::{BlockEntityPart, BlockFacing, build_chest_mesh};

            let eff_variant = if is_copper && variant == ChestVariant::Normal {
                ChestVariant::Copper
            } else {
                variant
            };
            let facing = BlockFacing::from_yaw_rad(yaw);
            let open_progress = (lid_angle_rad / std::f32::consts::FRAC_PI_2).clamp(0.0, 1.0);
            let kind = join.to_mesh_kind(eff_variant);
            let quads = build_chest_mesh(kind, facing, open_progress);

            let atlas_hit = entity_atlas.and_then(|al| {
                al.resolve_any(eff_variant.atlas_keys(join))
                    .map(|rect| (rect, al.width, al.height))
            });

            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in quads {
                let (color, tex_mode) = if atlas_hit.is_some() {
                    ([1.0, 1.0, 1.0], 3u32)
                } else {
                    let c = match (eff_variant, q.part) {
                        (ChestVariant::Copper, BlockEntityPart::ChestBase) => [0.76, 0.42, 0.28],
                        (ChestVariant::Copper, BlockEntityPart::ChestLid) => [0.82, 0.48, 0.32],
                        (ChestVariant::Copper, BlockEntityPart::ChestLatch) => [0.46, 0.72, 0.62],
                        (ChestVariant::Ender, BlockEntityPart::ChestBase) => [0.10, 0.16, 0.18],
                        (ChestVariant::Ender, BlockEntityPart::ChestLid) => [0.13, 0.21, 0.23],
                        (ChestVariant::Ender, BlockEntityPart::ChestLatch) => [0.48, 0.86, 0.74],
                        (ChestVariant::Trapped, BlockEntityPart::ChestLatch) => [0.86, 0.28, 0.20],
                        (ChestVariant::Christmas, BlockEntityPart::ChestBase) => [0.74, 0.16, 0.16],
                        (ChestVariant::Christmas, BlockEntityPart::ChestLid) => [0.80, 0.18, 0.18],
                        (ChestVariant::Christmas, BlockEntityPart::ChestLatch) => {
                            [0.94, 0.82, 0.24]
                        }
                        (_, BlockEntityPart::ChestBase) => [0.60, 0.40, 0.18],
                        (_, BlockEntityPart::ChestLid) => [0.66, 0.46, 0.22],
                        _ => [0.84, 0.84, 0.88],
                    };
                    (c, 0u32)
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    let raw_uv = q.uvs[idx];
                    let uv = if let Some((r, aw, ah)) = atlas_hit {
                        r.normalized_uv(aw, ah, raw_uv[0], raw_uv[1])
                    } else {
                        raw_uv
                    };
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv,
                        tex_mode,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::Bed {
            pos,
            facing,
            part,
            color,
        } => {
            let (pos, facing, part, color) = (*pos, *facing, *part, *color);
            use rc_mesh::block_entity_mesh::{BlockEntityPart, build_bed_part_mesh};
            let atlas_hit = entity_atlas.and_then(|al| {
                al.resolve_any(&[color.bed_atlas_key(), "entity/bed/red"])
                    .map(|rect| (rect, al.width, al.height))
            });
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in build_bed_part_mesh(facing, part) {
                let (vcol, tex_mode) = if atlas_hit.is_some() {
                    ([1.0, 1.0, 1.0], 3u32)
                } else {
                    let c = match q.part {
                        BlockEntityPart::BedLeg | BlockEntityPart::BedFrame => [0.56, 0.40, 0.22],
                        BlockEntityPart::BedPillow => [0.95, 0.95, 0.96],
                        _ => color.fallback_rgb(),
                    };
                    (c, 0u32)
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    let raw_uv = q.uvs[idx];
                    let uv = if let Some((r, aw, ah)) = atlas_hit {
                        r.normalized_uv(aw, ah, raw_uv[0], raw_uv[1])
                    } else {
                        raw_uv
                    };
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color: vcol,
                        uv,
                        tex_mode,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::ShulkerBox {
            pos,
            facing,
            color,
            open_progress,
        } => {
            let (pos, facing, color, open_progress) = (*pos, *facing, *color, *open_progress);
            use crate::block_entities::DyeColor;
            use rc_mesh::block_entity_mesh::build_shulker_box_oriented_mesh;
            let atlas_hit = entity_atlas.and_then(|al| {
                al.resolve_any(&[DyeColor::shulker_atlas_key(color), "entity/shulker/shulker"])
                    .map(|rect| (rect, al.width, al.height))
            });
            let fallback_col = color
                .map(|c| c.fallback_rgb())
                .unwrap_or([0.58, 0.40, 0.58]);
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in build_shulker_box_oriented_mesh(facing, open_progress) {
                let (vcol, tex_mode) = if atlas_hit.is_some() {
                    ([1.0, 1.0, 1.0], 3u32)
                } else {
                    (fallback_col, 0u32)
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    let raw_uv = q.uvs[idx];
                    let uv = if let Some((r, aw, ah)) = atlas_hit {
                        r.normalized_uv(aw, ah, raw_uv[0], raw_uv[1])
                    } else {
                        raw_uv
                    };
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color: vcol,
                        uv,
                        tex_mode,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::EnchantingBook {
            pos,
            book_yaw,
            book_open,
            bob_y,
            flip_left,
            flip_right,
        } => {
            let (pos, book_yaw, book_open, bob_y, flip_left, flip_right) =
                (*pos, *book_yaw, *book_open, *bob_y, *flip_left, *flip_right);
            use rc_mesh::block_entity_mesh::{BlockEntityPart, build_enchanting_book_ex_mesh};
            let atlas_hit = entity_atlas.and_then(|al| {
                al.resolve_any(&["entity/enchantment/enchanting_table_book"])
                    .map(|rect| (rect, al.width, al.height))
            });
            // Floating rotating open spellbook (0°->180° + turning pages) above the chunk's enchanting table
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in build_enchanting_book_ex_mesh(
                0.32 + bob_y,
                book_yaw,
                book_open,
                flip_left,
                flip_right,
            ) {
                let (color, tex_mode) = if atlas_hit.is_some() {
                    ([1.0, 1.0, 1.0], 3u32)
                } else {
                    let c = match q.part {
                        BlockEntityPart::BookCoverLeft | BlockEntityPart::BookCoverRight => {
                            [0.62, 0.14, 0.14]
                        }
                        BlockEntityPart::BookSpine => [0.88, 0.74, 0.24],
                        _ => [0.95, 0.91, 0.78],
                    };
                    (c, 0u32)
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    let raw_uv = q.uvs[idx];
                    let uv = if let Some((r, aw, ah)) = atlas_hit {
                        r.normalized_uv(aw, ah, raw_uv[0], raw_uv[1])
                    } else {
                        raw_uv
                    };
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv,
                        tex_mode,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::Campfire { pos, items } => {
            let base = Vec3::new(
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.455,
                pos[2] as f32 + 0.5,
            );
            let corners = [
                Vec3::new(-0.29, 0.0, -0.29),
                Vec3::new(0.29, 0.0, -0.29),
                Vec3::new(0.29, 0.0, 0.29),
                Vec3::new(-0.29, 0.0, 0.29),
            ];
            for (i, item_opt) in items.iter().enumerate() {
                let Some(raw_id) = item_opt.as_deref() else {
                    continue;
                };
                let short = raw_id.strip_prefix("minecraft:").unwrap_or(raw_id);
                let food_col = match short {
                    "beef" | "cooked_beef" => [0.68, 0.22, 0.20],
                    "porkchop" | "cooked_porkchop" => [0.84, 0.52, 0.48],
                    "chicken" | "cooked_chicken" => [0.88, 0.72, 0.58],
                    "mutton" | "cooked_mutton" => [0.74, 0.30, 0.28],
                    "rabbit" | "cooked_rabbit" => [0.80, 0.58, 0.48],
                    "cod" | "cooked_cod" => [0.72, 0.64, 0.50],
                    "salmon" | "cooked_salmon" => [0.80, 0.36, 0.32],
                    "potato" | "baked_potato" => [0.78, 0.62, 0.30],
                    "kelp" | "dried_kelp" => [0.28, 0.48, 0.22],
                    _ => [0.76, 0.54, 0.34],
                };
                let rot = glam::Mat3::from_rotation_y((i as f32) * std::f32::consts::FRAC_PI_2);
                push_entity_box_ex(
                    out,
                    base,
                    glam::Mat3::IDENTITY,
                    corners[i],
                    rot,
                    Vec3::new(0.145, 0.022, 0.145),
                    food_col,
                    [[0.0, 0.0, 1.0, 1.0]; 6],
                    0,
                    0,
                );
            }
        }
        crate::block_entities::BlockEntityRenderInfo::MovingPiston {
            pos,
            dir,
            progress_01,
            extending,
            color,
        } => {
            let t = if *extending {
                *progress_01
            } else {
                1.0 - *progress_01
            };
            let d = Vec3::new(dir[0] as f32, dir[1] as f32, dir[2] as f32);
            let center = Vec3::new(
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.5,
                pos[2] as f32 + 0.5,
            );
            let head_pos = center + d * (0.25 + t * 0.75);
            let face_half = Vec3::new(
                if dir[0] != 0 { 0.125 } else { 0.5 },
                if dir[1] != 0 { 0.125 } else { 0.5 },
                if dir[2] != 0 { 0.125 } else { 0.5 },
            );
            push_entity_box(
                out,
                head_pos,
                glam::Mat3::IDENTITY,
                Vec3::ZERO,
                face_half,
                0.0,
                *color,
            );
            let shaft_pos = center + d * (t * 0.45);
            let shaft_half = Vec3::new(
                if dir[0] != 0 { 0.35 } else { 0.125 },
                if dir[1] != 0 { 0.35 } else { 0.125 },
                if dir[2] != 0 { 0.35 } else { 0.125 },
            );
            push_entity_box(
                out,
                shaft_pos,
                glam::Mat3::IDENTITY,
                Vec3::ZERO,
                shaft_half,
                0.0,
                [0.62, 0.50, 0.32],
            );
        }
        crate::block_entities::BlockEntityRenderInfo::Spawner {
            pos,
            entity_id,
            is_trial,
            spin_phase,
        } => {
            let center = Vec3::new(
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.5,
                pos[2] as f32 + 0.5,
            );
            let cage_col = if *is_trial {
                [0.62, 0.38, 0.24]
            } else {
                [0.16, 0.20, 0.24]
            };
            for (cx, cz) in [(-0.46, -0.46), (0.46, -0.46), (-0.46, 0.46), (0.46, 0.46)] {
                push_entity_box(
                    out,
                    center,
                    glam::Mat3::IDENTITY,
                    Vec3::new(cx, 0.0, cz),
                    Vec3::new(0.035, 0.48, 0.035),
                    0.0,
                    cage_col,
                );
            }
            for cy in [-0.46, 0.46] {
                push_entity_box(
                    out,
                    center,
                    glam::Mat3::IDENTITY,
                    Vec3::new(0.0, cy, -0.46),
                    Vec3::new(0.49, 0.03, 0.03),
                    0.0,
                    cage_col,
                );
                push_entity_box(
                    out,
                    center,
                    glam::Mat3::IDENTITY,
                    Vec3::new(0.0, cy, 0.46),
                    Vec3::new(0.49, 0.03, 0.03),
                    0.0,
                    cage_col,
                );
            }
            let short = entity_id.strip_prefix("minecraft:").unwrap_or(entity_id);
            let mob_col = match short {
                "skeleton" | "stray" => [0.84, 0.84, 0.82],
                "spider" | "cave_spider" => [0.22, 0.18, 0.18],
                "creeper" => [0.26, 0.68, 0.24],
                "blaze" => [0.98, 0.72, 0.18],
                "breeze" => [0.66, 0.78, 0.94],
                "magma_cube" => [0.34, 0.10, 0.08],
                "slime" => [0.40, 0.84, 0.38],
                _ => [0.34, 0.56, 0.32],
            };
            let spin = glam::Mat3::from_rotation_y(*spin_phase);
            let mini_origin = center + Vec3::new(0.0, -0.18, 0.0);
            let s = 0.38_f32;
            push_entity_box(
                out,
                mini_origin,
                spin,
                Vec3::new(0.0, 1.38 * s, 0.0),
                Vec3::splat(0.24 * s),
                0.0,
                mob_col,
            );
            push_entity_box(
                out,
                mini_origin,
                spin,
                Vec3::new(0.0, 0.78 * s, 0.0),
                Vec3::new(0.22 * s, 0.36 * s, 0.14 * s),
                0.0,
                mob_col,
            );
            push_entity_box(
                out,
                mini_origin,
                spin,
                Vec3::new(-0.10 * s, 0.22 * s, 0.0),
                Vec3::new(0.09 * s, 0.24 * s, 0.09 * s),
                0.0,
                mob_col,
            );
            push_entity_box(
                out,
                mini_origin,
                spin,
                Vec3::new(0.10 * s, 0.22 * s, 0.0),
                Vec3::new(0.09 * s, 0.24 * s, 0.09 * s),
                0.0,
                mob_col,
            );
            let spark_col = if *is_trial {
                [0.32, 0.92, 0.98]
            } else {
                [1.0, 0.56, 0.14]
            };
            for i in 0..3 {
                let a = *spin_phase * 1.4 + (i as f32) * 2.094;
                let sp = Vec3::new(a.cos() * 0.28, (a * 1.7).sin() * 0.18, a.sin() * 0.28);
                push_entity_box_ex(
                    out,
                    center,
                    glam::Mat3::IDENTITY,
                    sp,
                    glam::Mat3::IDENTITY,
                    Vec3::splat(0.032),
                    spark_col,
                    [[0.0, 0.0, 1.0, 1.0]; 6],
                    0x20u32,
                    0,
                );
            }
        }
        crate::block_entities::BlockEntityRenderInfo::SignPost {
            pos,
            yaw,
            wood,
            kind,
            front_text,
            back_text,
        } => {
            use rc_mesh::block_entity_mesh::{BlockEntityPart, SignKind, build_sign_mesh};
            let (pos, yaw, wood, kind) = (*pos, *yaw, *wood, *kind);
            let is_hanging = matches!(
                kind,
                SignKind::CeilingHanging | SignKind::CeilingHangingV | SignKind::WallHanging
            );
            let atlas_hit = entity_atlas.and_then(|al| {
                al.resolve_any(&[
                    wood.sign_atlas_key(is_hanging),
                    if is_hanging {
                        "entity/signs/hanging/oak"
                    } else {
                        "entity/signs/oak"
                    },
                ])
                .map(|rect| (rect, al.width, al.height))
            });
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            let fallback_wood = wood.fallback_rgb();
            for q in build_sign_mesh(kind, yaw) {
                let (color, tex_mode) = if atlas_hit.is_some() {
                    ([1.0, 1.0, 1.0], 3u32)
                } else {
                    let c = match q.part {
                        BlockEntityPart::SignPost => [
                            fallback_wood[0] * 0.72,
                            fallback_wood[1] * 0.72,
                            fallback_wood[2] * 0.72,
                        ],
                        BlockEntityPart::SignChain => [0.34, 0.36, 0.40],
                        _ => fallback_wood,
                    };
                    (c, 0u32)
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    let raw_uv = q.uvs[idx];
                    let uv = if let Some((r, aw, ah)) = atlas_hit {
                        r.normalized_uv(aw, ah, raw_uv[0], raw_uv[1])
                    } else {
                        raw_uv
                    };
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv,
                        tex_mode,
                        tex_id: 0,
                    });
                }
            }
            // W33: Render 4-line 3D world-space text on front face (+0.004) and back face (-0.004)
            let (board_w, board_y0, board_h, front_z, back_z) = match kind {
                SignKind::Standing => (
                    24.0 / 16.0,
                    14.0 / 16.0,
                    12.0 / 16.0,
                    9.0 / 16.0,
                    Some(7.0 / 16.0),
                ),
                SignKind::Wall => (24.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0, 2.0 / 16.0, None),
                SignKind::CeilingHanging | SignKind::CeilingHangingV | SignKind::WallHanging => (
                    14.0 / 16.0,
                    0.0 / 16.0,
                    10.0 / 16.0,
                    9.0 / 16.0,
                    Some(7.0 / 16.0),
                ),
            };
            append_sign_face_text(
                out,
                [ox, oy, oz],
                yaw,
                board_w,
                board_y0,
                board_h,
                front_z + 0.004,
                false,
                front_text,
            );
            if let Some(bz) = back_z {
                append_sign_face_text(
                    out,
                    [ox, oy, oz],
                    yaw,
                    board_w,
                    board_y0,
                    board_h,
                    bz - 0.004,
                    true,
                    back_text,
                );
            }
        }
    }
}

/// Emit crisp 3D world-space 4-line text quads on one face of a sign board (offset `±0.004`
/// blocks from the wood surface to avoid Z-fighting). Glowing text (`has_glowing_text == true`)
/// emits an emissive dark outline behind emissive foreground text (`tex_mode = 0x20`).
#[allow(clippy::too_many_arguments)]
fn append_sign_face_text(
    out: &mut Vec<EntityVertex>,
    origin: [f32; 3],
    yaw: f32,
    board_w: f32,
    board_y0: f32,
    board_h: f32,
    local_z: f32,
    is_back: bool,
    face: &rc_proto::SignTextFace,
) {
    if face.lines.iter().all(|l| l.trim().is_empty()) {
        return;
    }
    let (sy, cy) = yaw.sin_cos();
    let xform = |lx: f32, ly: f32, lz: f32| -> [f32; 3] {
        let rx = lx - 0.5;
        let rz = lz - 0.5;
        [
            origin[0] + 0.5 + rx * cy + rz * sy,
            origin[1] + ly,
            origin[2] + 0.5 - rx * sy + rz * cy,
        ]
    };
    let raw_n = if is_back {
        [0.0f32, 0.0, -1.0]
    } else {
        [0.0f32, 0.0, 1.0]
    };
    let normal = [
        raw_n[0] * cy + raw_n[2] * sy,
        0.0,
        -raw_n[0] * sy + raw_n[2] * cy,
    ];

    let ink = crate::block_entities::sign_ink_rgb(&face.color);
    let glowing = face.has_glowing_text;
    let tex_mode = if glowing { 0x20u32 } else { 0u32 };
    let outline_col = [ink[0] * 0.22, ink[1] * 0.22, ink[2] * 0.22];

    let usable_w = board_w * 0.88;
    let line_step = (board_h * 0.82) / 4.0;
    let base_px = (line_step / 9.0).min(0.016);
    let top_y = board_y0 + board_h * 0.89;
    let z_dir = if is_back { -1.0f32 } else { 1.0f32 };

    let mut emit_quad =
        |x0: f32, y0: f32, x1: f32, y1: f32, lz: f32, color: [f32; 3], mode: u32| {
            let corners = if is_back {
                [
                    xform(x1, y0, lz),
                    xform(x0, y0, lz),
                    xform(x0, y1, lz),
                    xform(x1, y1, lz),
                ]
            } else {
                [
                    xform(x0, y0, lz),
                    xform(x1, y0, lz),
                    xform(x1, y1, lz),
                    xform(x0, y1, lz),
                ]
            };
            for &idx in &[0usize, 1, 2, 0, 2, 3] {
                out.push(EntityVertex {
                    pos: corners[idx],
                    normal,
                    color,
                    uv: [0.0, 0.0],
                    tex_mode: mode,
                    tex_id: 0,
                });
            }
        };

    for (line_idx, raw_line) in face.lines.iter().enumerate() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            continue;
        }
        let chars: Vec<char> = line.chars().take(24).collect();
        let total_cols = (chars.len() * 6).saturating_sub(1).max(1) as f32;
        let px = base_px.min(usable_w / total_cols);
        let line_w = total_cols * px;
        let line_top = top_y - (line_idx as f32) * line_step;
        let x_dir = if is_back { -1.0f32 } else { 1.0f32 };
        let start_x = 0.5 - x_dir * (line_w * 0.5);

        for (ci, &ch) in chars.iter().enumerate() {
            if ch == ' ' {
                continue;
            }
            let glyph = rc_hud::font::glyph_5x7(ch.to_ascii_uppercase());
            let char_x = start_x + x_dir * ((ci * 6) as f32 * px);
            for (row, &bits) in glyph.iter().enumerate() {
                if bits == 0 {
                    continue;
                }
                let py1 = line_top - (row as f32) * px;
                let py0 = py1 - px;
                let mut col = 0usize;
                while col < 5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        let run_start = col;
                        while col < 5 && (bits & (1 << (4 - col))) != 0 {
                            col += 1;
                        }
                        let a = char_x + x_dir * (run_start as f32 * px);
                        let b = char_x + x_dir * (col as f32 * px);
                        let (rx0, rx1) = if a <= b { (a, b) } else { (b, a) };
                        if glowing {
                            let oz = local_z - z_dir * 0.0008;
                            for (dx, dy) in [
                                (-px * 0.7, 0.0),
                                (px * 0.7, 0.0),
                                (0.0, -px * 0.7),
                                (0.0, px * 0.7),
                            ] {
                                emit_quad(
                                    rx0 + dx,
                                    py0 + dy,
                                    rx1 + dx,
                                    py1 + dy,
                                    oz,
                                    outline_col,
                                    0x20u32,
                                );
                            }
                        }
                        emit_quad(rx0, py0, rx1, py1, local_z, ink, tex_mode);
                    } else {
                        col += 1;
                    }
                }
            }
        }
    }
}

/// Official Minecraft painting metadata (`painting/<key>.png`, width/height in blocks).
pub struct PaintingSpec {
    pub key: &'static str,
    pub width_blocks: u8,
    pub height_blocks: u8,
}

/// Complete classic + 1.21+ Vanilla painting catalog (`1×1` through `4×4` blocks).
pub const PAINTING_CATALOG: &[PaintingSpec] = &[
    PaintingSpec {
        key: "painting/kebab",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/aztec",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/alban",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/aztec2",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/bomb",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/plant",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/wasteland",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/meditative",
        width_blocks: 1,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/pool",
        width_blocks: 2,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/courbet",
        width_blocks: 2,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/sea",
        width_blocks: 2,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/sunset",
        width_blocks: 2,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/creebet",
        width_blocks: 2,
        height_blocks: 1,
    },
    PaintingSpec {
        key: "painting/wanderer",
        width_blocks: 1,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/graham",
        width_blocks: 1,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/prairie_ride",
        width_blocks: 1,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/match",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/bust",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/stage",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/void",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/skull_and_roses",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/wither",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/baroque",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/humble",
        width_blocks: 2,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/bouquet",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/cavebird",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/cotan",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/endboss",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/fern",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/finding",
        width_blocks: 4,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/lowmist",
        width_blocks: 4,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/orb",
        width_blocks: 4,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/owlemons",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/passage",
        width_blocks: 4,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/pigscene",
        width_blocks: 4,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/pond",
        width_blocks: 3,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/sunflowers",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/tides",
        width_blocks: 3,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/fighters",
        width_blocks: 4,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/changing",
        width_blocks: 4,
        height_blocks: 2,
    },
    PaintingSpec {
        key: "painting/skeleton",
        width_blocks: 4,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/donkey_kong",
        width_blocks: 4,
        height_blocks: 3,
    },
    PaintingSpec {
        key: "painting/pointer",
        width_blocks: 4,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/burning_skull",
        width_blocks: 4,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/unpacked",
        width_blocks: 4,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/backyard",
        width_blocks: 3,
        height_blocks: 4,
    },
    PaintingSpec {
        key: "painting/dennis",
        width_blocks: 3,
        height_blocks: 3,
    },
];

/// Resolve a `minecraft:painting_variant` resource name or asset ID (e.g. `"minecraft:kebab"`,
/// `"kebab"`, or `"painting/kebab"`) to its canonical `PAINTING_CATALOG` index.
pub fn painting_catalog_index_by_name(name: &str) -> Option<i32> {
    let trimmed = name.trim();
    let slug = trimmed.strip_prefix("minecraft:").unwrap_or(trimmed);
    let slug = slug.strip_prefix("painting/").unwrap_or(slug);
    PAINTING_CATALOG
        .iter()
        .position(|spec| {
            let key_slug = spec.key.strip_prefix("painting/").unwrap_or(spec.key);
            key_slug.eq_ignore_ascii_case(slug)
        })
        .map(|idx| idx as i32)
}

pub fn append_painting(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    yaw: f32,
    variant_id: Option<i32>,
    skin_seed: u64,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let idx = match variant_id {
        Some(v) if v >= 0 => (v as usize) % PAINTING_CATALOG.len(),
        _ => (skin_seed as usize) % PAINTING_CATALOG.len(),
    };
    let spec = &PAINTING_CATALOG[idx];
    let hw = (spec.width_blocks as f32) * 0.5;
    let hh = (spec.height_blocks as f32) * 0.5;
    let half_d = 0.03125_f32; // 1px wood backing depth (1/16 block total)
    let rot_y = glam::Mat3::from_rotation_y(yaw);

    // Wooden backplate mapped to `painting/back` when available
    let back_rect = entity_atlas.and_then(|a| a.uv_rect("painting/back"));
    let (back_uvs, back_mode) = if let Some([u0, v0, u1, v1]) = back_rect {
        ([[u0, v0, u1, v1]; 6], 3u32)
    } else {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32)
    };
    push_entity_box_ex(
        out,
        origin,
        rot_y,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::new(hw, hh, half_d),
        if back_rect.is_some() {
            [1.0; 3]
        } else {
            [0.58, 0.42, 0.25]
        },
        back_uvs,
        back_mode,
        0,
    );

    // Front canvas quad offset slightly (+0.002) to prevent Z-fighting
    let front_z = half_d + 0.002;
    let art_rect = entity_atlas.and_then(|a| a.uv_rect(spec.key));
    let (u0, v0, u1, v1, art_mode, art_col) = if let Some([a0, b0, a1, b1]) = art_rect {
        (a0, b0, a1, b1, 3u32, [1.0; 3])
    } else {
        (0.0, 0.0, 1.0, 1.0, 0u32, [0.76, 0.62, 0.44])
    };
    let n = (rot_y * Vec3::Z).normalize().to_array();
    let pts = [
        Vec3::new(-hw, -hh, front_z),
        Vec3::new(hw, -hh, front_z),
        Vec3::new(hw, hh, front_z),
        Vec3::new(-hw, hh, front_z),
    ];
    let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    for i in [0, 1, 2, 0, 2, 3] {
        out.push(EntityVertex {
            pos: (origin + rot_y * pts[i]).to_array(),
            normal: n,
            color: art_col,
            uv: uvs[i],
            tex_mode: art_mode,
            tex_id: 0,
        });
    }
}

pub fn append_item_frame(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    is_glow: bool,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let origin = Vec3::from_array(ent.pos);
    // Support wall (`yaw`), floor (`head_pitch` < -0.7), or ceiling (`head_pitch` > 0.7) mounts
    let basis = if ent.head_pitch < -0.7 {
        glam::Mat3::from_rotation_y(ent.yaw)
            * glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2)
    } else if ent.head_pitch > 0.7 {
        glam::Mat3::from_rotation_y(ent.yaw)
            * glam::Mat3::from_rotation_x(std::f32::consts::FRAC_PI_2)
    } else {
        glam::Mat3::from_rotation_y(ent.yaw)
    };

    if ent.frame_item_is_map && ent.frame_item_tile > 0 {
        // Seamless full-block 16×16 borderless map wall tile
        let n = (basis * Vec3::Z).normalize().to_array();
        let z = 0.032_f32;
        let pts = [
            Vec3::new(-0.5, -0.5, z),
            Vec3::new(0.5, -0.5, z),
            Vec3::new(0.5, 0.5, z),
            Vec3::new(-0.5, 0.5, z),
        ];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let mode = if is_glow { 1u32 | 0x20u32 } else { 1u32 };
        for i in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: (origin + basis * pts[i]).to_array(),
                normal: n,
                color: [1.0; 3],
                uv: uvs[i],
                tex_mode: mode,
                tex_id: ent.frame_item_tile,
            });
        }
        return;
    }

    // Birch wood outer frame (12×12 inner opening, 1px rim, 1/16 block deep)
    let birch = [0.76, 0.67, 0.45];
    let frame_d = 0.03125_f32;
    let rim_h = 0.03125_f32;
    let outer = 0.375_f32; // 12×12 px => half = 6/16 = 0.375
    // Top & bottom bars
    push_entity_box(
        out,
        origin,
        basis,
        Vec3::new(0.0, outer - rim_h, 0.0),
        Vec3::new(outer, rim_h, frame_d),
        0.0,
        birch,
    );
    push_entity_box(
        out,
        origin,
        basis,
        Vec3::new(0.0, -outer + rim_h, 0.0),
        Vec3::new(outer, rim_h, frame_d),
        0.0,
        birch,
    );
    // Left & right bars
    let inner_h = outer - rim_h * 2.0;
    push_entity_box(
        out,
        origin,
        basis,
        Vec3::new(-outer + rim_h, 0.0, 0.0),
        Vec3::new(rim_h, inner_h, frame_d),
        0.0,
        birch,
    );
    push_entity_box(
        out,
        origin,
        basis,
        Vec3::new(outer - rim_h, 0.0, 0.0),
        Vec3::new(rim_h, inner_h, frame_d),
        0.0,
        birch,
    );

    // Leather backing (glow item frame backing is emissive)
    let back_rect = entity_atlas.and_then(|a| {
        if is_glow {
            a.uv_rect("entity/glow_item_frame")
        } else {
            a.uv_rect("entity/item_frame")
        }
    });
    let (back_uvs, back_mode, back_col) = if let Some([u0, v0, u1, v1]) = back_rect {
        (
            [[u0, v0, u1, v1]; 6],
            if is_glow { 3u32 | 0x20u32 } else { 3u32 },
            [1.0; 3],
        )
    } else if is_glow {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0x20u32, [0.98, 0.88, 0.56])
    } else {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32, [0.54, 0.34, 0.19])
    };
    push_entity_box_ex(
        out,
        origin,
        basis,
        Vec3::new(0.0, 0.0, -0.012),
        glam::Mat3::IDENTITY,
        Vec3::new(inner_h, inner_h, 0.016),
        back_col,
        back_uvs,
        back_mode,
        0,
    );

    // Mounted item rotated by `rotation * 45°`
    if ent.frame_item_tile > 0 {
        let angle = (ent.frame_rotation as f32) * std::f32::consts::FRAC_PI_4;
        let item_rot = glam::Mat3::from_rotation_z(-angle);
        let glint = if ent.frame_item_enchanted {
            0x10u32
        } else {
            0u32
        };
        let emissive = if is_glow { 0x20u32 } else { 0u32 };
        let mode = 1u32 | glint | emissive;
        if ent.frame_item_is_block {
            push_entity_box_ex(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.0, 0.045),
                item_rot,
                Vec3::splat(0.14),
                ent.frame_item_tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                ent.frame_item_tile,
            );
        } else {
            push_entity_sprite_slice(
                out,
                origin,
                basis,
                Vec3::new(0.0, 0.0, 0.036),
                item_rot,
                0.22,
                0.22,
                ent.frame_item_tint,
                mode,
                ent.frame_item_tile,
            );
        }
    }
}

/// Deterministic per-copy XYZ offsets matching Vanilla multi-item ground stack scatter.
fn dropped_stack_offset(seed: u32, copy_idx: usize) -> Vec3 {
    if copy_idx == 0 {
        return Vec3::ZERO;
    }
    let mut h = seed.wrapping_add((copy_idx as u32).wrapping_mul(0x9E37_79B9));
    let mut next_signed = || -> f32 {
        h ^= h << 13;
        h ^= h >> 17;
        h ^= h << 5;
        ((h & 0xFFFF) as f32 / 32767.5) - 1.0
    };
    Vec3::new(
        next_signed() * 0.13,
        next_signed() * 0.08,
        next_signed() * 0.13,
    )
}

pub fn append_dropped_item(
    out: &mut Vec<EntityVertex>,
    item: rc_gameplay::drops::DroppedItemRender,
    extruded_quads: Option<&[rc_mesh::item_model::ItemMeshQuad]>,
) {
    let rot_y = glam::Mat3::from_rotation_y(item.yaw);
    let copies = rc_gameplay::drops::vanilla_item_render_copies(item.count).max(1);
    let glint = if item.enchanted { 0x10u32 } else { 0u32 };

    for ci in 0..copies {
        let local_off = dropped_stack_offset(item.stack_seed, ci);
        let center_pos = item.pos + rot_y * local_off;

        if item.has_block_faces {
            // 0.25x scale real 6-face block model
            let h = 0.125 * item.height_ratio.clamp(0.125, 1.0);
            let half = Vec3::new(0.125, h, 0.125);
            let (hx, hy, hz) = (half.x, half.y, half.z);
            let faces: [([Vec3; 4], Vec3, u32, [f32; 3]); 6] = [
                // Top (+Y)
                (
                    [
                        Vec3::new(-hx, hy, hz),
                        Vec3::new(hx, hy, hz),
                        Vec3::new(hx, hy, -hz),
                        Vec3::new(-hx, hy, -hz),
                    ],
                    Vec3::Y,
                    item.block_tiles[0],
                    item.top_tint,
                ),
                // Bottom (-Y)
                (
                    [
                        Vec3::new(-hx, -hy, -hz),
                        Vec3::new(hx, -hy, -hz),
                        Vec3::new(hx, -hy, hz),
                        Vec3::new(-hx, -hy, hz),
                    ],
                    Vec3::NEG_Y,
                    item.block_tiles[1],
                    item.side_tint,
                ),
                // +X
                (
                    [
                        Vec3::new(hx, -hy, hz),
                        Vec3::new(hx, -hy, -hz),
                        Vec3::new(hx, hy, -hz),
                        Vec3::new(hx, hy, hz),
                    ],
                    Vec3::X,
                    item.block_tiles[2],
                    item.side_tint,
                ),
                // -X
                (
                    [
                        Vec3::new(-hx, -hy, -hz),
                        Vec3::new(-hx, -hy, hz),
                        Vec3::new(-hx, hy, hz),
                        Vec3::new(-hx, hy, -hz),
                    ],
                    Vec3::NEG_X,
                    item.block_tiles[3],
                    item.side_tint,
                ),
                // +Z
                (
                    [
                        Vec3::new(-hx, -hy, hz),
                        Vec3::new(hx, -hy, hz),
                        Vec3::new(hx, hy, hz),
                        Vec3::new(-hx, hy, hz),
                    ],
                    Vec3::Z,
                    item.block_tiles[4],
                    item.side_tint,
                ),
                // -Z
                (
                    [
                        Vec3::new(hx, -hy, -hz),
                        Vec3::new(-hx, -hy, -hz),
                        Vec3::new(-hx, hy, -hz),
                        Vec3::new(hx, hy, -hz),
                    ],
                    Vec3::NEG_Z,
                    item.block_tiles[5],
                    item.side_tint,
                ),
            ];
            let mode = 1u32 | glint;
            let uvs = [[0.0_f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            for (pts, n, tid, tint) in faces {
                let wn = (rot_y * n).normalize().to_array();
                let wp = pts.map(|p| (center_pos + rot_y * p).to_array());
                for idx in [0, 1, 2, 0, 2, 3] {
                    out.push(EntityVertex {
                        pos: wp[idx],
                        normal: wn,
                        color: tint,
                        uv: uvs[idx],
                        tex_mode: mode,
                        tex_id: tid,
                    });
                }
            }
        } else if item.is_extruded_item {
            // 0.5x scale 3D pixel-extruded icon (with glint if enchanted)
            let mode = 1u32 | glint;
            if let Some(quads) = extruded_quads.filter(|q| !q.is_empty()) {
                let scale = 0.5_f32;
                for q in quads {
                    let wn = (rot_y * Vec3::from_array(q.normal))
                        .normalize_or_zero()
                        .to_array();
                    for &idx in &[0usize, 1, 2, 0, 2, 3] {
                        let lp = q.positions[idx];
                        let centered = Vec3::new(lp[0] - 0.5, lp[1] - 0.5, lp[2] - 0.5) * scale;
                        let wp = center_pos + rot_y * centered;
                        out.push(EntityVertex {
                            pos: wp.to_array(),
                            normal: wn,
                            color: item.top_tint,
                            uv: q.uvs[idx],
                            tex_mode: mode,
                            tex_id: item.tile_idx,
                        });
                    }
                }
            } else {
                push_entity_sprite_slice(
                    out,
                    center_pos,
                    rot_y,
                    Vec3::ZERO,
                    glam::Mat3::IDENTITY,
                    0.25,
                    0.25,
                    item.top_tint,
                    mode,
                    item.tile_idx,
                );
            }
        } else {
            // Fallback 0.25x tinted cube
            let face_uvs = [[0.0, 0.0, 1.0, 1.0]; 6];
            push_entity_box_ex(
                out,
                center_pos,
                rot_y,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.125),
                item.color,
                face_uvs,
                glint,
                0,
            );
        }
    }
}
