//! First-person held arm, 3D mini-block, bow/crossbow/trident, 3D shield, held map, totem pop & fishing line mesh builders.

use glam::Vec3;

use crate::types::HeldItemRenderInfo;
use rc_gameplay::camera::Camera;
use crate::types::EntityVertex;

use super::{
    EntityAtlasLookup, moj_box_uvs_64, push_entity_box_ex, push_entity_sprite_slice,
    resolve_default_player_skin,
};

pub(super) fn item_euler_xyz_mat3(deg: [f32; 3]) -> glam::Mat3 {
    let rx = deg[0].to_radians();
    let ry = deg[1].to_radians();
    let rz = deg[2].to_radians();
    glam::Mat3::from_rotation_x(rx)
        * glam::Mat3::from_rotation_y(ry)
        * glam::Mat3::from_rotation_z(rz)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_entity_box_uv64_atlas(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    texture_keys: &[&str],
    box_uv: (u32, u32, u32, u32, u32),
) {
    let raw_uvs = moj_box_uvs_64(box_uv.0, box_uv.1, box_uv.2, box_uv.3, box_uv.4);
    if let Some((rect, aw, ah)) =
        entity_atlas.and_then(|a| a.resolve_any(texture_keys).map(|r| (r, a.width, a.height)))
    {
        let mapped = [
            {
                let [u0, v0, u1, v1] = raw_uvs[0];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
            {
                let [u0, v0, u1, v1] = raw_uvs[1];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
            {
                let [u0, v0, u1, v1] = raw_uvs[2];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
            {
                let [u0, v0, u1, v1] = raw_uvs[3];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
            {
                let [u0, v0, u1, v1] = raw_uvs[4];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
            {
                let [u0, v0, u1, v1] = raw_uvs[5];
                let a = rect.normalized_uv(aw, ah, u0, v0);
                let b = rect.normalized_uv(aw, ah, u1, v1);
                [a[0], a[1], b[0], b[1]]
            },
        ];
        push_entity_box_ex(
            out, origin, rot_y, center, local_rot, half, color, mapped, 3, 0,
        );
    } else {
        push_entity_box_ex(
            out, origin, rot_y, center, local_rot, half, color, raw_uvs, 0, 0,
        );
    }
}

/// W53: Render an authentic Vanilla 3D shield (`12×22×1` wood/iron-rimmed plate + back `2×6×6` handle)
/// textured directly from `entity/shield/shield_base_nopattern` / `entity/shield/shield_base` (64×64 UV layout).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_vanilla_shield_3d(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    scale: f32,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    push_vanilla_shield_3d_with_pattern(
        out,
        origin,
        rot,
        center,
        local_rot,
        scale,
        entity_atlas,
        None,
    );
}

/// F22 (v102): Render a 3D shield, reusing a cached `dynamic/shield/<sig>` composite texture from
/// `EntityTextureAtlas` when a banner-patterned shield key is provided.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_vanilla_shield_3d_with_pattern(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    scale: f32,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    composite_shield_key: Option<&str>,
) {
    let shield_keys_owned: [&str; 3];
    let shield_keys: &[&str] = if let Some(k) = composite_shield_key {
        shield_keys_owned = [
            k,
            "entity/shield/shield_base",
            "entity/shield/shield_base_nopattern",
        ];
        &shield_keys_owned
    } else {
        shield_keys_owned = [
            "entity/shield/shield_base_nopattern",
            "entity/shield/shield_base",
            "",
        ];
        &shield_keys_owned[..2]
    };
    let px = scale / 16.0;
    // 12×22×1 main shield plate (Vanilla UV origin 0,0)
    let plate_half = Vec3::new(6.0 * px, 11.0 * px, 0.5 * px);
    // 2×6×6 rear wooden grip handle (Vanilla UV origin 26,0)
    let handle_half = Vec3::new(1.0 * px, 3.0 * px, 3.0 * px);
    let handle_offset = local_rot * Vec3::new(0.0, 0.0, 3.5 * px);
    if entity_atlas
        .and_then(|a| a.resolve_any(shield_keys))
        .is_some()
    {
        push_entity_box_uv64_atlas(
            out,
            origin,
            rot,
            center,
            local_rot,
            plate_half,
            [1.0, 1.0, 1.0],
            entity_atlas,
            shield_keys,
            (0, 0, 12, 22, 1),
        );
        push_entity_box_uv64_atlas(
            out,
            origin,
            rot,
            center + handle_offset,
            local_rot,
            handle_half,
            [1.0, 1.0, 1.0],
            entity_atlas,
            shield_keys,
            (26, 0, 2, 6, 6),
        );
    } else {
        // Test/no-atlas procedural fallback: oak plate + iron top/bottom rims + rear grip
        push_entity_box_ex(
            out,
            origin,
            rot,
            center,
            local_rot,
            plate_half,
            [0.64, 0.49, 0.29],
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
        let rim_half = Vec3::new(6.3 * px, 1.1 * px, 0.65 * px);
        push_entity_box_ex(
            out,
            origin,
            rot,
            center + local_rot * Vec3::new(0.0, 10.2 * px, 0.0),
            local_rot,
            rim_half,
            [0.70, 0.72, 0.75],
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot,
            center + local_rot * Vec3::new(0.0, -10.2 * px, 0.0),
            local_rot,
            rim_half,
            [0.70, 0.72, 0.75],
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
        push_entity_box_ex(
            out,
            origin,
            rot,
            center + handle_offset,
            local_rot,
            handle_half,
            [0.46, 0.34, 0.20],
            [[0.0, 0.0, 1.0, 1.0]; 6],
            0,
            0,
        );
    }
}

/// W54: Render Vanilla paper map (`map/map_background` parchment + live 128×128 RGBA8 canvas)
/// with rotated white player directional arrow and red X treasure decoration markers.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_vanilla_held_map(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot: glam::Mat3,
    half_size: f32,
    map_info: crate::types::ActiveMapRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let normal = (rot * Vec3::Z).normalize_or_zero().to_array();
    let emit_quad = |out: &mut Vec<EntityVertex>,
                     hs: f32,
                     z: f32,
                     color: [f32; 3],
                     tex_mode: u32,
                     u0: f32,
                     v0: f32,
                     u1: f32,
                     v1: f32| {
        let p0 = (origin + rot * Vec3::new(-hs, -hs, z)).to_array();
        let p1 = (origin + rot * Vec3::new(hs, -hs, z)).to_array();
        let p2 = (origin + rot * Vec3::new(hs, hs, z)).to_array();
        let p3 = (origin + rot * Vec3::new(-hs, hs, z)).to_array();
        let mk = |pos: [f32; 3], uv: [f32; 2]| EntityVertex {
            pos,
            normal,
            color,
            uv,
            tex_mode,
            tex_id: 0,
        };
        out.push(mk(p0, [u0, v1]));
        out.push(mk(p1, [u1, v1]));
        out.push(mk(p2, [u1, v0]));
        out.push(mk(p0, [u0, v1]));
        out.push(mk(p2, [u1, v0]));
        out.push(mk(p3, [u0, v0]));
    };

    // 1. Parchment border backing (`textures/map/map_background.png` from official jar)
    if let Some((rect, aw, ah)) = entity_atlas.and_then(|a| {
        a.resolve_any(&["map/map_background"])
            .map(|r| (r, a.width, a.height))
    }) {
        let uv0 = rect.normalized_uv(aw, ah, 0.0, 0.0);
        let uv1 = rect.normalized_uv(aw, ah, 1.0, 1.0);
        emit_quad(
            out,
            half_size,
            0.0,
            [1.0, 1.0, 1.0],
            3,
            uv0[0],
            uv0[1],
            uv1[0],
            uv1[1],
        );
    } else {
        emit_quad(
            out,
            half_size,
            0.0,
            [0.85, 0.77, 0.60],
            0,
            0.0,
            0.0,
            1.0,
            1.0,
        );
    }

    // 2. Live 128×128 RGBA8 terrain canvas inset inside parchment frame
    let inner_hs = half_size * 0.87;
    let map_key = rc_assets::dynamic_map_atlas_key(map_info.map_id);
    if let Some((rect, aw, ah)) = entity_atlas.and_then(|a| {
        a.resolve_any(&[map_key.as_str()])
            .map(|r| (r, a.width, a.height))
    }) {
        let uv0 = rect.normalized_uv(aw, ah, 0.0, 0.0);
        let uv1 = rect.normalized_uv(aw, ah, 1.0, 1.0);
        emit_quad(
            out,
            inner_hs,
            0.002,
            [1.0, 1.0, 1.0],
            3,
            uv0[0],
            uv0[1],
            uv1[0],
            uv1[1],
        );
    } else {
        emit_quad(
            out,
            inner_hs,
            0.002,
            [0.76, 0.69, 0.52],
            0,
            0.0,
            0.0,
            1.0,
            1.0,
        );
    }

    // 3. Decoration markers (Red X treasure icons = type 26, other players = white arrow)
    for &m in map_info.markers.iter().take(map_info.marker_count.min(8)) {
        let mx = m.x * inner_hs;
        let my = -m.z * inner_hs;
        let ms = half_size * 0.09;
        if m.icon_type == 26 {
            // Red X buried treasure marker (two crossed diagonal strokes)
            for angle in [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4] {
                let (s, c) = angle.sin_cos();
                let u = Vec3::new(c, s, 0.0) * ms;
                let v = Vec3::new(-s, c, 0.0) * (ms * 0.24);
                let ctr = Vec3::new(mx, my, 0.0045);
                let p0 = (origin + rot * (ctr - u - v)).to_array();
                let p1 = (origin + rot * (ctr + u - v)).to_array();
                let p2 = (origin + rot * (ctr + u + v)).to_array();
                let p3 = (origin + rot * (ctr - u + v)).to_array();
                for p in [p0, p1, p2, p0, p2, p3] {
                    out.push(EntityVertex {
                        pos: p,
                        normal,
                        color: [0.88, 0.14, 0.12],
                        uv: [0.0, 0.0],
                        tex_mode: 0,
                        tex_id: 0,
                    });
                }
            }
        } else {
            let (s, c) = m.rot_rad.sin_cos();
            let dir = Vec3::new(s, c, 0.0) * ms;
            let perp = Vec3::new(-c, s, 0.0) * (ms * 0.65);
            let ctr = Vec3::new(mx, my, 0.0045);
            let tip = (origin + rot * (ctr + dir)).to_array();
            let left = (origin + rot * (ctr - dir * 0.7 - perp)).to_array();
            let right = (origin + rot * (ctr - dir * 0.7 + perp)).to_array();
            for p in [tip, left, right] {
                out.push(EntityVertex {
                    pos: p,
                    normal,
                    color: [0.98, 0.98, 0.98],
                    uv: [0.0, 0.0],
                    tex_mode: 0,
                    tex_id: 0,
                });
            }
        }
    }

    // 4. Local player rotated white directional arrow at map center
    let (s, c) = (-map_info.player_yaw).sin_cos();
    let arrow_sz = half_size * 0.095;
    let dir = Vec3::new(s, c, 0.0) * arrow_sz;
    let perp = Vec3::new(-c, s, 0.0) * (arrow_sz * 0.65);
    let ctr = Vec3::new(0.0, 0.0, 0.0055);
    let tip = (origin + rot * (ctr + dir)).to_array();
    let left = (origin + rot * (ctr - dir * 0.65 - perp)).to_array();
    let right = (origin + rot * (ctr - dir * 0.65 + perp)).to_array();
    for p in [tip, left, right] {
        out.push(EntityVertex {
            pos: p,
            normal,
            color: [1.0, 1.0, 1.0],
            uv: [0.0, 0.0],
            tex_mode: 0,
            tex_id: 0,
        });
    }
}

/// W55: Emit a 16-segment Catenary/parabolic sagging black fishing line from `rod_tip` to `bobber_pos`.
fn push_fishing_line_catenary(out: &mut Vec<EntityVertex>, rod_tip: Vec3, bobber_pos: Vec3) {
    const SEGS: usize = 16;
    let half_w = 0.0045_f32;
    let color = [0.05, 0.05, 0.06];
    let pt = |t: f32| -> Vec3 {
        let linear = rod_tip.lerp(bobber_pos, t);
        let sag = -0.58
            * t
            * (1.0 - t)
            * 4.0
            * 0.25
            * (rod_tip.distance(bobber_pos) * 0.14).clamp(0.15, 1.35);
        linear + Vec3::new(0.0, sag, 0.0)
    };
    for i in 0..SEGS {
        let t0 = i as f32 / SEGS as f32;
        let t1 = (i + 1) as f32 / SEGS as f32;
        let a = pt(t0);
        let b = pt(t1);
        let seg = b - a;
        let side = seg.cross(Vec3::Y).normalize_or_zero();
        let perp = if side.length_squared() > 1e-5 {
            side * half_w
        } else {
            Vec3::X * half_w
        };
        let normal = seg.cross(perp).normalize_or_zero().to_array();
        let p0 = (a - perp).to_array();
        let p1 = (a + perp).to_array();
        let p2 = (b + perp).to_array();
        let p3 = (b - perp).to_array();
        for p in [p0, p1, p2, p0, p2, p3] {
            out.push(EntityVertex {
                pos: p,
                normal,
                color,
                uv: [0.0, 0.0],
                tex_mode: 0,
                tex_id: 0,
            });
        }
    }
}

/// W59: Render the real 3D extruded `item/totem_of_undying` tumbling out from deep inside the screen.
pub fn append_totem_pop_3d(
    out: &mut Vec<EntityVertex>,
    camera: &Camera,
    anim: &rc_hud::vanilla_atmosphere::TotemPopAnim,
    tile_idx: u32,
    extruded_quads: Option<&[rc_mesh::item_model::ItemMeshQuad]>,
) {
    let Some(pose) = anim.pose() else { return };
    let fwd = camera.forward().normalize();
    let right = camera.right().normalize();
    let up = right.cross(fwd).normalize();
    let basis = glam::Mat3::from_cols(right, up, -fwd);
    let anchor = camera.pos + fwd * pose.depth;
    let rot =
        basis * glam::Mat3::from_rotation_z(pose.rot_z) * glam::Mat3::from_rotation_y(pose.rot_y);
    let tint = [pose.alpha, pose.alpha, pose.alpha];
    let mut mode: u32 = 1; // atlas sprite mode
    mode = (mode & 0x3F) | 0x40 | (15 << 8) | (15 << 12); // fullbright emissive

    if let Some(quads) = extruded_quads {
        for q in quads {
            let wn = (rot * Vec3::from_array(q.normal))
                .normalize_or_zero()
                .to_array();
            for &idx in &[0usize, 1, 2, 0, 2, 3] {
                let lp = q.positions[idx];
                let centered = Vec3::new(lp[0] - 0.5, lp[1] - 0.5, lp[2] - 0.5) * pose.scale;
                let wp = anchor + rot * centered;
                out.push(EntityVertex {
                    pos: wp.to_array(),
                    normal: wn,
                    color: tint,
                    uv: q.uvs[idx],
                    tex_mode: mode,
                    tex_id: tile_idx,
                });
            }
        }
    } else {
        let half = pose.scale * 0.45;
        let corners = [
            Vec3::new(-half, -half, 0.0),
            Vec3::new(half, -half, 0.0),
            Vec3::new(half, half, 0.0),
            Vec3::new(-half, half, 0.0),
        ];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let wn = (rot * Vec3::Z).normalize_or_zero().to_array();
        for &idx in &[0usize, 1, 2, 0, 2, 3] {
            let wp = anchor + rot * corners[idx];
            out.push(EntityVertex {
                pos: wp.to_array(),
                normal: wn,
                color: tint,
                uv: uvs[idx],
                tex_mode: mode,
                tex_id: tile_idx,
            });
        }
    }
}

pub fn append_first_person_hand(
    out: &mut Vec<EntityVertex>,
    camera: &Camera,
    held: HeldItemRenderInfo,
    extruded_quads: Option<&[rc_mesh::item_model::ItemMeshQuad]>,
    block_quads: Option<&[rc_world::PrebakedModelQuad]>,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let fwd = camera.forward().normalize();
    let right = camera.right().normalize();
    let up = right.cross(fwd).normalize();
    let basis = glam::Mat3::from_cols(right, up, -fwd);

    // Authentic Vanilla Minecraft swing curve: sin(sqrt(swing) * PI) + smooth equip swap raise/lower
    let swing_p = held.swing_progress.clamp(0.0, 1.0);
    let swing_arc = (swing_p.sqrt() * std::f32::consts::PI).sin();
    let swing_sq = (swing_p * swing_p * std::f32::consts::PI).sin();
    let equip_p = held.equip_progress.clamp(0.0, 1.0);
    let equip_drop = (1.0 - equip_p) * 0.34;
    let bob_x = (held.bob_phase * 0.5).cos() * 0.016;
    let bob_y = (held.bob_phase).sin().abs() * 0.018;

    let side: f32 = if held.main_hand_left { -1.0 } else { 1.0 };
    let view_ctx = if held.main_hand_left {
        rc_mesh::item_model::ItemViewContext::FirstPersonLeft
    } else {
        rc_mesh::item_model::ItemViewContext::FirstPersonRight
    };
    let use_action = if swing_p > 0.001 {
        rc_mesh::item_model::ItemUseAction::Swing(swing_p)
    } else {
        rc_mesh::item_model::ItemUseAction::None
    };

    let offset_cam = Vec3::new(
        side * (0.27 + bob_x - swing_arc * 0.14),
        -0.23 - bob_y - equip_drop + (swing_p.sqrt() * std::f32::consts::TAU).sin() * 0.04,
        -0.44 + swing_arc * 0.11,
    );
    let world_origin = camera.pos + basis * offset_cam;
    let hand_rot = basis
        * glam::Mat3::from_rotation_y(side * (-0.35 - swing_sq * 0.45))
        * glam::Mat3::from_rotation_x(-0.22 - swing_arc * 0.72)
        * glam::Mat3::from_rotation_z(side * (-swing_arc * 0.18));

    if !held.occupied {
        // Resolve current player's real 64x64 skin (custom UUID skin -> 9 default 26.4.1 wide/slim skins)
        let (skin_primary, default_slim) = resolve_default_player_skin(held.player_skin_seed);
        let is_slim = held.player_skin_slim.unwrap_or(default_slim);
        let dyn_skin_key = if held.player_skin_uuid != [0u8; 16] {
            Some(rc_assets::dynamic_skin_atlas_key(held.player_skin_uuid))
        } else {
            None
        };
        let skin_keys: Vec<&str> = if let Some(ref k) = dyn_skin_key {
            vec![k.as_str(), skin_primary]
        } else {
            vec![skin_primary]
        };

        let arm_w_px: u32 = if is_slim { 3 } else { 4 };
        let half_w = if is_slim { 0.046_f32 } else { 0.062_f32 };
        let half_h = 0.186_f32;
        let half_d = 0.062_f32;
        let arm_half = Vec3::new(half_w, half_h, half_d);
        // Second-layer sleeve cuff inflated by +0.25 px in Vanilla model units
        let sleeve_half = Vec3::new(
            half_w + half_w * (0.25 / arm_w_px as f32),
            half_h + half_h * (0.25 / 12.0),
            half_d + half_d * (0.25 / 4.0),
        );
        let (inner_uv, outer_uv) = if held.main_hand_left {
            ((32, 48, arm_w_px, 12, 4), (48, 48, arm_w_px, 12, 4))
        } else {
            ((40, 16, arm_w_px, 12, 4), (40, 32, arm_w_px, 12, 4))
        };

        // 1:1 Mojang `ItemInHandRenderer.renderPlayerArm` first-person orientation & swing:
        // Ry(side*45°) * Rz(side*120°) * Rx(200°) * Ry(side*-135°) * Rz(180°)
        // Places the shoulder/sleeve (+Y local) off the bottom-right corner and extends the
        // fist (-Y local) forward-upward toward the crosshair. Swing pivots around the shoulder
        // so the fist punches inward/forward (-Z) while the sleeve stays anchored offscreen.
        let swing_f = swing_p.sqrt();
        let swing_y = (swing_f * std::f32::consts::TAU).sin();
        let swing_z = (swing_p * std::f32::consts::PI).sin();
        let arm_local_rot = glam::Mat3::from_rotation_y(side * 45.0_f32.to_radians())
            * glam::Mat3::from_rotation_z(side * 120.0_f32.to_radians())
            * glam::Mat3::from_rotation_x(200.0_f32.to_radians())
            * glam::Mat3::from_rotation_y(side * -135.0_f32.to_radians())
            * glam::Mat3::from_rotation_z(std::f32::consts::PI);
        let swing_rot = glam::Mat3::from_rotation_y(side * (swing_arc * 48.0_f32.to_radians()))
            * glam::Mat3::from_rotation_z(side * (-swing_sq * 18.0_f32.to_radians()))
            * glam::Mat3::from_rotation_x(swing_arc * 16.0_f32.to_radians());
        let shoulder_local = Vec3::new(0.0, half_h, 0.0);
        let shoulder_rest_cam = arm_local_rot * shoulder_local;
        let shoulder_swung_cam = (swing_rot * arm_local_rot) * shoulder_local;
        let base_center_cam = Vec3::new(
            side * (0.42 + bob_x - swing_arc * 0.19),
            -0.35 - bob_y - equip_drop + swing_y * 0.11,
            -0.48 - swing_z * 0.18,
        );
        let arm_origin = camera.pos + basis * (base_center_cam + shoulder_rest_cam - shoulder_swung_cam);
        let arm_rot_parent = basis * swing_rot;

        // Inner skin arm
        push_entity_box_uv64_atlas(
            out,
            arm_origin,
            arm_rot_parent,
            Vec3::ZERO,
            arm_local_rot,
            arm_half,
            [1.0, 1.0, 1.0],
            entity_atlas,
            &skin_keys,
            inner_uv,
        );
        // Inflated second-layer sleeve cuff (3D layered skin parity, gated by skin_layers_mask)
        let sleeve_bit = if held.main_hand_left { 0x04u8 } else { 0x08u8 };
        if (held.player_skin_layers & sleeve_bit) != 0 {
            push_entity_box_uv64_atlas(
                out,
                arm_origin,
                arm_rot_parent,
                Vec3::ZERO,
                arm_local_rot,
                sleeve_half,
                [1.0, 1.0, 1.0],
                entity_atlas,
                &skin_keys,
                outer_uv,
            );
        }
    } else if let Some(map_info) = held.active_map {
        // W54: Two-handed centered parchment map (empty offhand) vs single-hand lower-right map
        let two_handed = !held.offhand.occupied;
        let pitch_lift = (-camera.pitch).clamp(0.0, 1.15) / 1.15;
        if two_handed {
            let map_offset = Vec3::new(
                bob_x * 0.4,
                -0.19 + pitch_lift * 0.14 - bob_y * 0.4 - equip_drop,
                -0.43 + pitch_lift * 0.08,
            );
            let map_origin = camera.pos + basis * map_offset;
            let map_rot = basis * glam::Mat3::from_rotation_x(-0.22 + pitch_lift * 0.24);
            let half_sz = 0.175 + pitch_lift * 0.045;
            push_vanilla_held_map(out, map_origin, map_rot, half_sz, map_info, entity_atlas);
            // Both arms gripping sides of the parchment
            let (skin_primary, default_slim) = resolve_default_player_skin(held.player_skin_seed);
            let is_slim = held.player_skin_slim.unwrap_or(default_slim);
            let arm_w_px: u32 = if is_slim { 3 } else { 4 };
            let skin_keys = [skin_primary];
            for arm_side in [-1.0_f32, 1.0_f32] {
                let uv = if arm_side < 0.0 {
                    (32, 48, arm_w_px, 12, 4)
                } else {
                    (40, 16, arm_w_px, 12, 4)
                };
                push_entity_box_uv64_atlas(
                    out,
                    map_origin,
                    map_rot,
                    Vec3::new(arm_side * (half_sz + 0.032), -half_sz * 0.45, -0.02),
                    glam::Mat3::from_rotation_z(arm_side * 0.28)
                        * glam::Mat3::from_rotation_x(0.45),
                    Vec3::new(if is_slim { 0.028 } else { 0.034 }, 0.11, 0.034),
                    [1.0, 1.0, 1.0],
                    entity_atlas,
                    &skin_keys,
                    uv,
                );
            }
        } else {
            let map_offset = Vec3::new(
                side * (0.24 + bob_x),
                -0.17 + pitch_lift * 0.06 - bob_y - equip_drop,
                -0.44,
            );
            let map_origin = camera.pos + basis * map_offset;
            let map_rot = basis
                * glam::Mat3::from_rotation_y(side * -0.28)
                * glam::Mat3::from_rotation_x(-0.14 + pitch_lift * 0.12);
            push_vanilla_held_map(out, map_origin, map_rot, 0.135, map_info, entity_atlas);
        }
    } else if held.is_shield {
        let blk = held.shield_block_blend.clamp(0.0, 1.0);
        let smooth = blk * blk * (3.0 - 2.0 * blk);
        let sh_offset = Vec3::new(
            side * (0.26 - smooth * 0.17 + bob_x * (1.0 - smooth)),
            -0.23 + smooth * 0.09 - bob_y * (1.0 - smooth) - equip_drop,
            -0.44 + smooth * 0.07,
        );
        let sh_origin = camera.pos + basis * sh_offset;
        let sh_rot = basis
            * glam::Mat3::from_rotation_y(side * (-0.30 + smooth * 0.42))
            * glam::Mat3::from_rotation_x(-0.14 + smooth * 0.16)
            * glam::Mat3::from_rotation_z(side * (0.06 - smooth * 0.18));
        let shield_key = held
            .shield_pattern_sig
            .map(|sig| rc_assets::banner_composite_atlas_key(
                rc_assets::BannerCompositeTarget::Shield,
                sig,
            ));
        push_vanilla_shield_3d_with_pattern(
            out,
            sh_origin,
            sh_rot,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            0.28,
            entity_atlas,
            shield_key.as_deref(),
        );
    } else if held.block_state.is_some() {
        // Real 3D BlockStateId model with Mojang `models/block/block.json` firstperson_righthand:
        // rotation: [0, 45, 0], scale: [0.4, 0.4, 0.4]
        let tr = rc_mesh::item_model::compute_item_display_transform(
            rc_mesh::item_model::ItemDisplayKind::Block,
            view_ctx,
            rc_mesh::item_model::ItemUseAction::None,
        );
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        // Compensate for `hand_rot`'s base -0.35 rad Y yaw so held blocks show Vanilla's crisp 45° isometric diamond.
        let blk_rot = glam::Mat3::from_rotation_y(side * 0.35) * item_euler_xyz_mat3(tr.rotation_deg);
        let blk_scale = Vec3::from_array(tr.scale) * 0.44;
        let blk_local_off = Vec3::new(side * 0.03, 0.025, -0.055);
        let anchor = world_origin + hand_rot * blk_local_off;

        if let Some(quads) = block_quads.filter(|q| !q.is_empty()) {
            let full_rot = hand_rot * blk_rot;
            for q in quads {
                let wn = (full_rot * Vec3::from_array(q.normal))
                    .normalize_or_zero()
                    .to_array();
                let color = if q.tint_index.is_some() {
                    held.tint
                } else {
                    [1.0, 1.0, 1.0]
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let c = q.corners[idx];
                    let centered = Vec3::new(c[0] - 0.5, c[1] - 0.5, c[2] - 0.5) * blk_scale;
                    let wp = anchor + full_rot * centered;
                    out.push(EntityVertex {
                        pos: wp.to_array(),
                        normal: wn,
                        color,
                        uv: q.uvs[idx],
                        tex_mode: mode,
                        tex_id: q.tile_id as u32,
                    });
                }
            }
        } else {
            push_entity_box_ex(
                out,
                world_origin,
                hand_rot,
                blk_local_off,
                blk_rot,
                blk_scale * 0.5,
                held.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                held.tile_idx,
            );
        }
    } else {
        // 3D extruded 2D item: distinguishes `item/handheld` (tools/weapons), `item/generated` (food/ingots/dust),
        // and W52 ranged weapon draw/tremor/charge poses (bow, crossbow, trident).
        let use_action = match held.ranged_state {
            crate::types::RangedWeaponState::Bow { charge, .. } if charge > 0.001 => {
                rc_mesh::item_model::ItemUseAction::BowDraw(charge)
            }
            crate::types::RangedWeaponState::Crossbow { pulling, .. } if pulling > 0.001 => {
                rc_mesh::item_model::ItemUseAction::BowDraw(pulling)
            }
            _ => use_action,
        };
        let tr = rc_mesh::item_model::compute_item_display_transform(
            held.display_kind,
            view_ctx,
            use_action,
        );
        let mut item_rot = item_euler_xyz_mat3(tr.rotation_deg);
        let mut scale = 0.25_f32 * (tr.scale[0] / 0.68).clamp(0.65, 1.25);
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        let mut anchor_local =
            if held.display_kind == rc_mesh::item_model::ItemDisplayKind::Handheld {
                Vec3::new(-side * 0.018, 0.072, -0.012)
            } else {
                Vec3::new(-side * 0.014, 0.052, 0.004)
            };
        match held.ranged_state {
            crate::types::RangedWeaponState::Bow { charge, pull_time } if charge > 0.001 => {
                // Smoothly pull bow closer to center-right; high-frequency Vanilla tremor at full draw (>= 0.90s)
                let pull = charge.clamp(0.0, 1.0);
                anchor_local += Vec3::new(-side * 0.065 * pull, 0.025 * pull, 0.055 * pull);
                if pull_time >= 0.90 {
                    let t = held.weapon_time;
                    let tremor_x = (t * 28.0).sin() * 0.0028;
                    let tremor_y = (t * 41.0).cos() * 0.0024;
                    anchor_local += Vec3::new(tremor_x, tremor_y, 0.0);
                }
                scale *= 1.0 + pull * 0.08;
            }
            crate::types::RangedWeaponState::Crossbow { pulling, charged } => {
                if charged != crate::types::CrossbowProjectile::None {
                    // Ready-to-fire leveled chest pose with arrow/firework loaded
                    anchor_local = Vec3::new(-side * 0.085, 0.042, 0.025);
                    item_rot = glam::Mat3::from_rotation_y(-side * 0.12)
                        * glam::Mat3::from_rotation_x(-0.18);
                } else if pulling > 0.001 {
                    let p = pulling.clamp(0.0, 1.0);
                    anchor_local += Vec3::new(-side * 0.055 * p, 0.018 * p, 0.065 * p);
                    item_rot *= glam::Mat3::from_rotation_x(-0.22 * p);
                }
            }
            crate::types::RangedWeaponState::Trident {
                charge,
                riptide_spin,
            } => {
                if riptide_spin > 0.001 {
                    // Forward spiral thrust pose during Riptide dash
                    let spin = held.weapon_time * 24.0;
                    anchor_local = Vec3::new(-side * 0.03, 0.02, -0.08);
                    item_rot =
                        glam::Mat3::from_rotation_z(spin) * glam::Mat3::from_rotation_x(-1.15);
                } else if charge > 0.001 {
                    // Inverted raised over-the-shoulder throw wind-up
                    let p = charge.clamp(0.0, 1.0);
                    anchor_local += Vec3::new(side * 0.025 * p, 0.115 * p, 0.075 * p);
                    item_rot = item_rot
                        * glam::Mat3::from_rotation_x(std::f32::consts::PI * 0.65 * p)
                        * glam::Mat3::from_rotation_z(side * 0.35 * p);
                }
            }
            _ => {}
        }
        match held.hand_use_pose {
            crate::types::HandUsePose::EatDrink { time, is_drink } => {
                // High-frequency cosine chewing/sipping bob at lower-center mouth
                let chew = (time * 28.0).cos() * if is_drink { 0.008 } else { 0.018 };
                let lift = (time / 0.14).clamp(0.0, 1.0);
                anchor_local = anchor_local.lerp(Vec3::new(-side * 0.14, 0.02 + chew, 0.09), lift);
                item_rot = item_rot
                    * glam::Mat3::from_rotation_x(
                        if is_drink { -0.55 } else { 0.25 + chew * 6.0 } * lift,
                    )
                    * glam::Mat3::from_rotation_y(-side * 0.65 * lift);
            }
            crate::types::HandUsePose::Brush { time } => {
                // Gentle left-right horizontal sand/gravel brushing sweep
                let sweep = (time * 10.0).sin();
                anchor_local += Vec3::new(-side * 0.06 + sweep * 0.045, 0.03, -0.04);
                item_rot = item_rot
                    * glam::Mat3::from_rotation_y(sweep * 0.45)
                    * glam::Mat3::from_rotation_z(sweep * 0.28)
                    * glam::Mat3::from_rotation_x(-0.35);
            }
            crate::types::HandUsePose::GoatHorn { time } => {
                // Lift horn to lips in blowing posture
                let lift = (time / 0.15).clamp(0.0, 1.0);
                anchor_local = anchor_local.lerp(Vec3::new(-side * 0.15, 0.04, 0.10), lift);
                item_rot = item_rot
                    * glam::Mat3::from_rotation_y(-side * 0.85 * lift)
                    * glam::Mat3::from_rotation_x(0.32 * lift);
            }
            crate::types::HandUsePose::None => {}
        }
        if let Some(quads) = extruded_quads {
            let full_rot = hand_rot * item_rot;
            let anchor = world_origin + hand_rot * anchor_local;
            for q in quads {
                let wn = (full_rot * Vec3::from_array(q.normal))
                    .normalize_or_zero()
                    .to_array();
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let lp = q.positions[idx];
                    let centered = Vec3::new(lp[0] - 0.5, lp[1] - 0.5, lp[2] - 0.5) * scale;
                    let wp = anchor + full_rot * centered;
                    out.push(EntityVertex {
                        pos: wp.to_array(),
                        normal: wn,
                        color: held.tint,
                        uv: q.uvs[idx],
                        tex_mode: mode,
                        tex_id: held.tile_idx,
                    });
                }
            }
        } else {
            let slice_size = scale * 0.52;
            for dz in [
                -0.0042_f32,
                -0.0030,
                -0.0018,
                -0.0006,
                0.0006,
                0.0018,
                0.0030,
                0.0042,
            ] {
                let slice_off = item_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    world_origin,
                    hand_rot,
                    anchor_local + slice_off,
                    item_rot,
                    slice_size,
                    slice_size,
                    held.tint,
                    mode,
                    held.tile_idx,
                );
            }
        }
        // F19: Render multi-layer composite item overlays (potions, dyed armor, tipped arrows) in first-person hand
        if held.composite_layers.iter().any(Option::is_some) {
            let mut layers = Vec::with_capacity(4);
            layers.push(rc_assets::gui_icons::EvaluatedItemLayer {
                model_id: String::new(),
                texture_key: String::new(),
                tile_idx: Some(held.tile_idx),
                tint_rgb: held.tint,
            });
            for (tile_idx, tint_rgb) in held.composite_layers.into_iter().flatten() {
                layers.push(rc_assets::gui_icons::EvaluatedItemLayer {
                    model_id: String::new(),
                    texture_key: String::new(),
                    tile_idx: Some(tile_idx),
                    tint_rgb,
                });
            }
            let appearance = rc_assets::gui_icons::EvaluatedItemAppearance {
                layers,
                primary_model: String::new(),
                primary_tile: Some(held.tile_idx),
                primary_tint: held.tint,
                hand_animation_on_swap: true,
                oversized_in_gui: false,
                primary_special: None,
            };
            append_first_person_composite_layers(
                out,
                world_origin,
                hand_rot,
                anchor_local,
                item_rot,
                scale * 0.52,
                held.enchanted,
                &appearance,
            );
        }
    }

    // W55: Connect 16-segment Catenary black fishing line from first-person rod tip to bobber
    if let Some(bobber_arr) = held.fishing_bobber_pos {
        let rod_tip = world_origin + hand_rot * Vec3::new(-side * 0.06, 0.17, -0.10);
        push_fishing_line_catenary(out, rod_tip, Vec3::from_array(bobber_arr));
    }

    // Authentic Vanilla Java first-person off-hand item (torch / shield / block):
    // Maintains its own calm breathing sway independent of main-hand swing/mining.
    if held.offhand.occupied {
        let oh = held.offhand;
        let oh_breathe_y = (held.weapon_time * 1.8).sin() * 0.0045;
        let oh_breathe_x = (held.weapon_time * 1.1).cos() * 0.0025;
        let oh_offset = Vec3::new(
            -side * (0.27 + bob_x * 0.65 + oh_breathe_x),
            -0.24 - bob_y * 0.65 + oh_breathe_y,
            -0.44,
        );
        let oh_origin = camera.pos + basis * oh_offset;
        let oh_rot = basis
            * glam::Mat3::from_rotation_y(side * 0.32)
            * glam::Mat3::from_rotation_x(-0.18 + oh_breathe_y * 2.0);
        let mode = if oh.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if oh.is_shield {
            let blk = held.shield_block_blend.clamp(0.0, 1.0);
            let smooth = blk * blk * (3.0 - 2.0 * blk);
            let sh_offset = Vec3::new(
                -side * (0.27 - smooth * 0.18 + (bob_x * 0.65 + oh_breathe_x) * (1.0 - smooth)),
                -0.25 + smooth * 0.11 + (-bob_y * 0.65 + oh_breathe_y) * (1.0 - smooth),
                -0.44 + smooth * 0.07,
            );
            let sh_origin = camera.pos + basis * sh_offset;
            let sh_rot = basis
                * glam::Mat3::from_rotation_y(side * (0.36 - smooth * 0.48))
                * glam::Mat3::from_rotation_x(-0.18 + smooth * 0.18)
                * glam::Mat3::from_rotation_z(side * (-0.08 + smooth * 0.20));
            let shield_key = oh
                .shield_pattern_sig
                .map(|sig| rc_assets::banner_composite_atlas_key(
                    rc_assets::BannerCompositeTarget::Shield,
                    sig,
                ));
            push_vanilla_shield_3d_with_pattern(
                out,
                sh_origin,
                sh_rot,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                0.28,
                entity_atlas,
                shield_key.as_deref(),
            );
        } else if oh.is_tool {
            let tool_rot = glam::Mat3::from_rotation_y(-side * 0.56)
                * glam::Mat3::from_rotation_z(-side * 0.14)
                * glam::Mat3::from_rotation_x(-0.10);
            for dz in [
                -0.0042_f32,
                -0.0030,
                -0.0018,
                -0.0006,
                0.0006,
                0.0018,
                0.0030,
                0.0042,
            ] {
                let slice_off = tool_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    oh_origin,
                    oh_rot,
                    Vec3::new(side * 0.025, 0.035, -0.015) + slice_off,
                    tool_rot,
                    0.118,
                    0.118,
                    oh.tint,
                    mode,
                    oh.tile_idx,
                );
            }
        } else {
            push_entity_box_ex(
                out,
                oh_origin,
                oh_rot,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.082),
                oh.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                oh.tile_idx,
            );
        }
    }
}

// ============================================================================
// Item State Model & Texture Evaluation Sync for First-Person Hand (F19)
// ============================================================================

/// Derive an [`rc_assets::gui_icons::ItemRenderState`] directly from the live
/// first-person [`HeldItemRenderInfo`] so held-item models & textures stay in sync
/// with GUI isometric icons.
pub fn item_state_from_held(
    item_id: &str,
    held: &HeldItemRenderInfo,
) -> rc_assets::gui_icons::ItemRenderState {
    let display_context = if held.main_hand_left {
        "firstperson_lefthand"
    } else {
        "firstperson_righthand"
    };

    let (using_item, pull_progress, charge_type) = match held.ranged_state {
        crate::types::RangedWeaponState::Bow { charge, .. } => {
            (charge > 0.001, charge.clamp(0.0, 1.0), None)
        }
        crate::types::RangedWeaponState::Crossbow { pulling, charged } => {
            let ct = match charged {
                crate::types::CrossbowProjectile::Arrow => Some("arrow"),
                crate::types::CrossbowProjectile::Firework => Some("rocket"),
                crate::types::CrossbowProjectile::None => None,
            };
            (pulling > 0.001, pulling.clamp(0.0, 1.0), ct)
        }
        crate::types::RangedWeaponState::Trident { charge, .. } => {
            (charge > 0.001, charge.clamp(0.0, 1.0), None)
        }
        crate::types::RangedWeaponState::None => {
            let active_pose = !matches!(held.hand_use_pose, crate::types::HandUsePose::None)
                || held.shield_block_blend > 0.01;
            (active_pose, 0.0, None)
        }
    };

    rc_assets::gui_icons::ItemRenderState {
        item_id: item_id.to_string(),
        using_item,
        broken: false,
        damaged: false,
        fishing_rod_cast: held.fishing_bobber_pos.is_some(),
        display_context,
        charge_type,
        custom_model_data_str: None,
        custom_model_data_flag: None,
        dye_rgb: None,
        potion_rgb: None,
        pull_progress,
        bundle_selected_item: None,
        bundle_fullness: 0.0,
        compass_angle: 0.0,
        clock_time: 0.0,
    }
}

/// Evaluate `item_id` (and optional F18 `ItemDefinition`) against `held` state and
/// synchronize `held.tile_idx` + `held.tint` for first-person rendering.
#[allow(dead_code)]
pub fn sync_held_item_with_state(
    held: &mut HeldItemRenderInfo,
    atlas: &rc_assets::VanillaAtlas,
    definition: Option<&rc_mesh::item_model::ItemDefinition>,
    item_id: &str,
) -> Result<rc_assets::gui_icons::EvaluatedItemAppearance, String> {
    sync_held_item_with_full_state(held, atlas, definition, item_id, None, 0.0, 0.0)
}

/// Evaluate `item_id` (including bow/crossbow/fishing rod/bundle/compass/clock state)
/// and synchronize `held.tile_idx`, `held.tint`, and `held.composite_layers`.
pub fn sync_held_item_with_full_state(
    held: &mut HeldItemRenderInfo,
    atlas: &rc_assets::VanillaAtlas,
    definition: Option<&rc_mesh::item_model::ItemDefinition>,
    item_id: &str,
    bundle: Option<&rc_inventory::BundleContents>,
    compass_angle: f32,
    clock_time: f32,
) -> Result<rc_assets::gui_icons::EvaluatedItemAppearance, String> {
    let mut state = item_state_from_held(item_id, held);
    state.compass_angle = compass_angle;
    state.clock_time = clock_time;
    if let Some(b) = bundle {
        if rc_inventory::tooltip::is_bundle_item_id(item_id) {
            state.bundle_fullness = (b.weight() as f32 / 64.0).clamp(0.0, 1.0);
            if let Some((sel_id, _)) = b.items.get(b.selected_idx) {
                state.bundle_selected_item = Some(sel_id.clone());
            }
        }
    }
    let appearance = rc_assets::gui_icons::evaluate_item_appearance(atlas, definition, &state)?;
    if let Some(tile) = appearance.primary_tile {
        held.tile_idx = tile;
    }
    held.tint = appearance.primary_tint;
    held.composite_layers = [None; 3];
    if appearance.layers.len() > 1 {
        for (idx, layer) in appearance.layers.iter().skip(1).take(3).enumerate() {
            if let Some(tile) = layer.tile_idx {
                held.composite_layers[idx] = Some((tile, layer.tint_rgb));
            }
        }
    }
    Ok(appearance)
}

/// Append extra composite item sprite layers (layer index >= 1) in first-person view
/// with subtle Z separation so multi-layer `minecraft:composite` items (e.g. dyed armor
/// overlays, potion liquid + bottle) match their GUI icons.
#[allow(clippy::too_many_arguments)]
pub fn append_first_person_composite_layers(
    out: &mut Vec<EntityVertex>,
    world_origin: Vec3,
    hand_rot: glam::Mat3,
    anchor_local: Vec3,
    item_rot: glam::Mat3,
    slice_size: f32,
    enchanted: bool,
    appearance: &rc_assets::gui_icons::EvaluatedItemAppearance,
) {
    let mode = if enchanted { 1u32 | 0x10u32 } else { 1u32 };
    for (layer_idx, layer) in appearance.layers.iter().enumerate().skip(1) {
        let Some(tile_idx) = layer.tile_idx else {
            continue;
        };
        let z_bias = (layer_idx as f32) * 0.0009;
        for dz in [-0.0042_f32 - z_bias, 0.0042_f32 + z_bias] {
            let slice_off = item_rot * Vec3::new(0.0, 0.0, dz);
            push_entity_sprite_slice(
                out,
                world_origin,
                hand_rot,
                anchor_local + slice_off,
                item_rot,
                slice_size,
                slice_size,
                layer.tint_rgb,
                mode,
                tile_idx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_held() -> HeldItemRenderInfo {
        HeldItemRenderInfo {
            color: [1.0, 1.0, 1.0],
            tile_idx: 0,
            tint: [1.0, 1.0, 1.0],
            is_tool: true,
            display_kind: rc_mesh::item_model::ItemDisplayKind::Handheld,
            block_state: None,
            enchanted: false,
            occupied: true,
            swing_progress: 0.0,
            bob_phase: 0.0,
            equip_progress: 0.0,
            main_hand_left: false,
            player_skin_uuid: [0; 16],
            player_skin_seed: 0,
            player_skin_slim: None,
            player_skin_layers: 0x7F,
            ranged_state: crate::types::RangedWeaponState::None,
            weapon_time: 0.0,
            is_shield: false,
            shield_pattern_sig: None,
            shield_block_blend: 0.0,
            hand_use_pose: crate::types::HandUsePose::None,
            active_map: None,
            fishing_bobber_pos: None,
            composite_layers: [None; 3],
            offhand: crate::types::OffhandRenderInfo {
                occupied: false,
                tile_idx: 0,
                tint: [1.0, 1.0, 1.0],
                is_tool: false,
                is_shield: false,
                shield_pattern_sig: None,
                enchanted: false,
            },
        }
    }

    #[test]
    fn first_person_held_syncs_ranged_and_composite_layers() {
        let mut atlas = rc_assets::VanillaAtlas::empty_for_tests();
        atlas
            .tile_index
            .insert("item/crossbow_standby".to_string(), 20);
        atlas
            .tile_index
            .insert("item/crossbow_arrow".to_string(), 21);
        atlas
            .tile_index
            .insert("item/crossbow_glow".to_string(), 22);

        let def = rc_mesh::item_model::parse_item_definition_json(
            r#"{
                "model": {
                    "type": "minecraft:composite",
                    "models": [
                        {
                            "type": "minecraft:select",
                            "property": "minecraft:charge_type",
                            "cases": [
                                {
                                    "when": "arrow",
                                    "model": { "type": "minecraft:model", "model": "minecraft:item/crossbow_arrow" }
                                }
                            ],
                            "fallback": { "type": "minecraft:model", "model": "minecraft:item/crossbow_standby" }
                        },
                        {
                            "type": "minecraft:model",
                            "model": "minecraft:item/crossbow_glow",
                            "tints": [{ "type": "minecraft:constant", "value": 65280 }]
                        }
                    ]
                }
            }"#,
        )
        .unwrap();

        let mut held = dummy_held();
        held.ranged_state = crate::types::RangedWeaponState::Crossbow {
            pulling: 0.0,
            charged: crate::types::CrossbowProjectile::Arrow,
        };
        let app = sync_held_item_with_state(&mut held, &atlas, Some(&def), "crossbow").unwrap();
        assert_eq!(held.tile_idx, 21);
        assert_eq!(app.layers.len(), 2);

        let mut verts = Vec::new();
        append_first_person_composite_layers(
            &mut verts,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            0.12,
            false,
            &app,
        );
        // 1 extra layer * 2 slices * 12 verts/slice (front+back quad) = 24 verts
        assert!(!verts.is_empty());
        assert!(verts.iter().all(|v| v.tex_id == 22));
    }

    #[test]
    fn first_person_arm_matrix_and_bundle_sync_do_not_regress() {
        let mut out = Vec::new();
        let cam = rc_gameplay::camera::Camera::new(glam::Vec3::new(0.0, 64.0, 0.0), 0.0, 0.0);
        let mut held = dummy_held();
        held.occupied = false;
        append_first_person_hand(&mut out, &cam, held, None, None, None);
        assert!(!out.is_empty());
        assert!(out.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));

        let atlas = rc_assets::VanillaAtlas::placeholder_atlas();
        let mut bundle_held = dummy_held();
        bundle_held.occupied = true;
        let bundle = rc_inventory::BundleContents {
            items: vec![("minecraft:emerald".to_owned(), 4)],
            selected_idx: 0,
        };
        let app = sync_held_item_with_full_state(
            &mut bundle_held,
            &atlas,
            None,
            "minecraft:bundle",
            Some(&bundle),
            0.0,
            0.0,
        )
        .expect("bundle sync");
        assert!(!app.primary_model.is_empty());
    }
}
