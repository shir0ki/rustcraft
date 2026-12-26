// Opaque/cutout terrain, shadow cascades, LabPBR POM, and PBR/Vanilla lighting.


struct ShadowVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) tex_id: u32,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) mat_flags: u32,
};

fn build_shadow_out(input: VsIn, light_vp: mat4x4<f32>) -> ShadowVsOut {
    let world_pos = decode_local_pos(input.word0) + input.section_offset.xyz;
    let uv_out = vec2<f32>(
        f32(input.word1 & 0x1FFu),
        f32((input.word1 >> 9u) & 0x1FFu),
    ) * (1.0 / 256.0);
    let tex_id = input.word2 & 0xFFFFu;
    let mat_flags = ((input.word2 >> 16u) & 0x07u) | (((input.word2 >> 27u) & 0x1Fu) << 3u);
    var out: ShadowVsOut;
    out.clip_pos = light_vp * vec4<f32>(world_pos, 1.0);
    out.tex_id = tex_id;
    out.uv = uv_out;
    out.mat_flags = mat_flags;
    return out;
}

/// W73: Near Cascade (0..36m) depth shadow caster with cutout alpha test for leafy dappled shadows.
@vertex
fn shadow_near_vs(input: VsIn) -> ShadowVsOut {
    return build_shadow_out(input, globals.light_view_proj);
}

/// W73: Far Cascade (36..200m) depth shadow caster for distant mountain & forest silhouettes.
@vertex
fn shadow_far_vs(input: VsIn) -> ShadowVsOut {
    return build_shadow_out(input, globals.light_view_proj_far);
}

/// W73: Depth-only cutout alpha-discard fragment shader (leaves, grass, vines, fences cast crisp holes).
@fragment
fn shadow_cutout_fs(input: ShadowVsOut) {
    let is_cutout = (input.mat_flags & 0x40u) != 0u;
    if (!is_cutout) {
        return;
    }
    let is_direct = (input.mat_flags & 1u) != 0u;
    let tile_idx = resolve_tile(input.tex_id, is_direct);
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let uv_c = clamp(input.uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let px = clamp(vec2<i32>(floor(uv_c * 16.0)), vec2<i32>(0), vec2<i32>(15));
    let a = textureLoad(atlas_tex, vec2<i32>(i32(col * 16u) + px.x, i32(row * 16u) + px.y), 0).a;
    if (a < 0.45) {
        discard;
    }
}

struct ShadowColorOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) tex_id: u32,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) mat_flags: u32,
    @location(3) tint: vec3<f32>,
};

/// W73: Translucent Colored Shadow Map caster (stained glass, ice, slime, water in Near Cascade).
@vertex
fn shadow_color_vs(input: VsIn) -> ShadowColorOut {
    let world_pos = decode_local_pos(input.word0) + input.section_offset.xyz;
    let uv_out = vec2<f32>(
        f32(input.word1 & 0x1FFu),
        f32((input.word1 >> 9u) & 0x1FFu),
    ) * (1.0 / 256.0);
    let tex_id = input.word2 & 0xFFFFu;
    let mat_flags = ((input.word2 >> 16u) & 0x07u) | (((input.word2 >> 27u) & 0x1Fu) << 3u);
    let vert_rgb = vec3<f32>(
        f32(input.word3 & 0xFFu),
        f32((input.word3 >> 8u) & 0xFFu),
        f32((input.word3 >> 16u) & 0xFFu),
    ) * (1.0 / 255.0);
    var out: ShadowColorOut;
    out.clip_pos = globals.light_view_proj * vec4<f32>(world_pos, 1.0);
    out.tex_id = tex_id;
    out.uv = uv_out;
    out.mat_flags = mat_flags;
    out.tint = select(vec3<f32>(1.0), pow(vert_rgb, vec3<f32>(2.2)), (input.word3 & 0x00FFFFFFu) != 0x00FFFFFFu);
    return out;
}

/// W73: Outputs multiplicative sunlight transmission RGB into 1024x1024 `shadow_color_map`.
@fragment
fn shadow_color_fs(input: ShadowColorOut) -> @location(0) vec4<f32> {
    let is_direct = (input.mat_flags & 1u) != 0u;
    let tint_mode = (input.mat_flags >> 1u) & 3u;
    let is_water = tint_mode == 3u;
    let tile_idx = resolve_tile(input.tex_id, is_direct);
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let uv_c = clamp(input.uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let px = clamp(vec2<i32>(floor(uv_c * 16.0)), vec2<i32>(0), vec2<i32>(15));
    let tex = textureLoad(atlas_tex, vec2<i32>(i32(col * 16u) + px.x, i32(row * 16u) + px.y), 0);
    if (tex.a < 0.04) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    if (is_water) {
        let water_trans = mix(vec3<f32>(1.0), vec3<f32>(0.42, 0.78, 0.96), 0.42);
        return vec4<f32>(water_trans, 1.0);
    }
    // Boost saturation slightly so cathedral stained glass casts vivid jewel-toned light patches
    let raw_c = tex.rgb * input.tint;
    let luma = dot(raw_c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let vivid = clamp(mix(vec3<f32>(luma), raw_c, 1.35) * 1.22, vec3<f32>(0.08), vec3<f32>(1.0));
    let filter_strength = clamp(tex.a * 0.92, 0.22, 0.86);
    let trans = mix(vec3<f32>(1.0), vivid, filter_strength);
    return vec4<f32>(trans, 1.0);
}

fn resolve_tile(tex_id: u32, is_direct: bool) -> u32 {
    return select(globals.render_meta.w, tex_id, is_direct);
}

/// Bilinear fetch strictly clamped inside one atlas tile at `mip` (0..=4),
/// using premultiplied-alpha weighting in linear space to eliminate dark halos on cutout edges.
fn sample_atlas_tile_bilinear(col: u32, row: u32, uv_c: vec2<f32>, mip: u32) -> vec4<f32> {
    let tile_dim = 16u >> mip;
    let base_x = i32(col * tile_dim);
    let base_y = i32(row * tile_dim);
    if (tile_dim <= 1u) {
        return textureLoad(atlas_tex, vec2<i32>(base_x, base_y), i32(mip));
    }
    let max_idx = i32(tile_dim) - 1;
    let p = uv_c * f32(tile_dim) - vec2<f32>(0.5);
    let p0 = vec2<i32>(floor(p));
    let f = fract(p);
    let x0 = clamp(p0.x, 0, max_idx);
    let x1 = clamp(p0.x + 1, 0, max_idx);
    let y0 = clamp(p0.y, 0, max_idx);
    let y1 = clamp(p0.y + 1, 0, max_idx);

    let c00 = textureLoad(atlas_tex, vec2<i32>(base_x + x0, base_y + y0), i32(mip));
    let c10 = textureLoad(atlas_tex, vec2<i32>(base_x + x1, base_y + y0), i32(mip));
    let c01 = textureLoad(atlas_tex, vec2<i32>(base_x + x0, base_y + y1), i32(mip));
    let c11 = textureLoad(atlas_tex, vec2<i32>(base_x + x1, base_y + y1), i32(mip));

    let w00 = (1.0 - f.x) * (1.0 - f.y);
    let w10 = f.x * (1.0 - f.y);
    let w01 = (1.0 - f.x) * f.y;
    let w11 = f.x * f.y;

    let a = c00.a * w00 + c10.a * w10 + c01.a * w01 + c11.a * w11;
    let rgb_pm = c00.rgb * (c00.a * w00)
        + c10.rgb * (c10.a * w10)
        + c01.rgb * (c01.a * w01)
        + c11.rgb * (c11.a * w11);
    let rgb_plain = c00.rgb * w00 + c10.rgb * w10 + c01.rgb * w01 + c11.rgb * w11;
    let rgb = select(rgb_plain, rgb_pm / max(a, 1e-5), a > 1e-4);
    return vec4<f32>(rgb, a);
}

/// Tile-clamped trilinear sample between `floor(lod)` and `ceil(lod)` in `[0, max_mip]`.
fn sample_atlas_tile_trilinear(col: u32, row: u32, uv_c: vec2<f32>, lod: f32, max_mip: u32) -> vec4<f32> {
    let clamped_lod = clamp(lod, 0.0, f32(max_mip));
    let mip0 = u32(floor(clamped_lod));
    let mip1 = min(mip0 + 1u, max_mip);
    let c0 = sample_atlas_tile_bilinear(col, row, uv_c, mip0);
    if (mip0 == mip1) {
        return c0;
    }
    let c1 = sample_atlas_tile_bilinear(col, row, uv_c, mip1);
    return mix(c0, c1, fract(clamped_lod));
}

/// Core atlas sampler with precomputed uniform-control-flow texel derivatives (`dux`, `duy`).
/// Safe to invoke inside non-uniform branches (e.g. after W72 POM UV displacement).
fn sample_atlas_tile_with_derivs(tile_idx: u32, uv: vec2<f32>, dux: vec2<f32>, duy: vec2<f32>) -> vec4<f32> {
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;

    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let texel_pos = uv_c * 16.0;
    let len_x = length(dux);
    let len_y = length(duy);
    let major_len = max(len_x, len_y);
    let minor_len = min(len_x, len_y);
    let max_mip = min((globals.render_meta.y >> 11u) & 0x7u, 4u);

    // Close-up magnification: IQ / Cole sub-pixel smooth-step filter
    if (major_len < 1.0 || max_mip == 0u) {
        let fw = clamp(sqrt(dux * dux + duy * duy), vec2<f32>(1e-4), vec2<f32>(1.0));
        let tx = texel_pos - vec2<f32>(0.5);
        let fl = floor(tx);
        let fr = fract(tx);
        let aa_frac = clamp((fr - vec2<f32>(0.5)) / fw + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
        let aa_uv = clamp((fl + aa_frac + vec2<f32>(0.5)) / 16.0, vec2<f32>(0.0), vec2<f32>(1.0));
        return sample_atlas_tile_bilinear(col, row, aa_uv, 0u);
    }

    // Grazing-angle 4-tap anisotropic filtering along the major derivative axis
    let aniso_ratio = clamp(major_len / max(minor_len, 1e-4), 1.0, 4.0);
    if (aniso_ratio > 1.35) {
        let major_axis = select(duy, dux, len_x >= len_y);
        let aniso_lod = log2(max(major_len / aniso_ratio, 1.0));
        let step_uv = major_axis / 16.0;
        let offsets = array<f32, 4>(-0.375, -0.125, 0.125, 0.375);
        var acc_rgb_pm = vec3<f32>(0.0);
        var acc_rgb_plain = vec3<f32>(0.0);
        var acc_a = 0.0;
        for (var i = 0u; i < 4u; i++) {
            let tap_uv = clamp(uv_c + step_uv * offsets[i], vec2<f32>(0.001), vec2<f32>(0.999));
            let s = sample_atlas_tile_trilinear(col, row, tap_uv, aniso_lod, max_mip);
            acc_rgb_pm += s.rgb * s.a;
            acc_rgb_plain += s.rgb;
            acc_a += s.a;
        }
        let out_a = acc_a * 0.25;
        let out_rgb = select(acc_rgb_plain * 0.25, acc_rgb_pm / max(acc_a, 1e-5), acc_a > 1e-4);
        return vec4<f32>(out_rgb, out_a);
    }

    // Standard mid/far trilinear mipmap interpolation
    let lod = log2(max(major_len, 1.0));
    return sample_atlas_tile_trilinear(col, row, uv_c, lod, max_mip);
}

/// W71: Zero-bleed linear bilinear fetch inside one 16x16 LabPBR tile at `mip` (0..=4).
fn sample_pbr_tex_bilinear(tex: texture_2d<f32>, col: u32, row: u32, uv_c: vec2<f32>, mip: u32) -> vec4<f32> {
    let tile_dim = 16u >> mip;
    let base_x = i32(col * tile_dim);
    let base_y = i32(row * tile_dim);
    if (tile_dim <= 1u) {
        return textureLoad(tex, vec2<i32>(base_x, base_y), i32(mip));
    }
    let max_idx = i32(tile_dim) - 1;
    let p = uv_c * f32(tile_dim) - vec2<f32>(0.5);
    let p0 = vec2<i32>(floor(p));
    let f = fract(p);
    let x0 = clamp(p0.x, 0, max_idx);
    let x1 = clamp(p0.x + 1, 0, max_idx);
    let y0 = clamp(p0.y, 0, max_idx);
    let y1 = clamp(p0.y + 1, 0, max_idx);
    let c00 = textureLoad(tex, vec2<i32>(base_x + x0, base_y + y0), i32(mip));
    let c10 = textureLoad(tex, vec2<i32>(base_x + x1, base_y + y0), i32(mip));
    let c01 = textureLoad(tex, vec2<i32>(base_x + x0, base_y + y1), i32(mip));
    let c11 = textureLoad(tex, vec2<i32>(base_x + x1, base_y + y1), i32(mip));
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

/// W71: Zero-bleed linear nearest fetch inside one 16x16 LabPBR tile at `mip` (preserves discrete metal/emissive codes).
fn sample_pbr_tex_nearest(tex: texture_2d<f32>, col: u32, row: u32, uv_c: vec2<f32>, mip: u32) -> vec4<f32> {
    let tile_dim = 16u >> mip;
    let base_x = i32(col * tile_dim);
    let base_y = i32(row * tile_dim);
    let max_idx = i32(tile_dim) - 1;
    let px = clamp(i32(floor(uv_c.x * f32(tile_dim))), 0, max_idx);
    let py = clamp(i32(floor(uv_c.y * f32(tile_dim))), 0, max_idx);
    return textureLoad(tex, vec2<i32>(base_x + px, base_y + py), i32(mip));
}

/// W71: Tile-clamped trilinear LabPBR normal map sampler.
fn sample_pbr_normal_tile(tile_idx: u32, uv: vec2<f32>, dux: vec2<f32>, duy: vec2<f32>) -> vec4<f32> {
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let max_mip = min((globals.render_meta.y >> 11u) & 0x7u, 4u);
    let major_len = max(length(dux), length(duy));
    let lod = clamp(log2(max(major_len, 1.0)), 0.0, f32(max_mip));
    let mip0 = u32(floor(lod));
    let mip1 = min(mip0 + 1u, max_mip);
    let c0 = sample_pbr_tex_bilinear(atlas_normal_tex, col, row, uv_c, mip0);
    if (mip0 == mip1) {
        return c0;
    }
    let c1 = sample_pbr_tex_bilinear(atlas_normal_tex, col, row, uv_c, mip1);
    return mix(c0, c1, fract(lod));
}

/// W71: Tile-clamped LabPBR specular map sampler (nearest within mip0 to avoid metal/dielectric G-channel bleed).
fn sample_pbr_specular_tile(tile_idx: u32, uv: vec2<f32>, dux: vec2<f32>, duy: vec2<f32>) -> vec4<f32> {
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let max_mip = min((globals.render_meta.y >> 11u) & 0x7u, 4u);
    let major_len = max(length(dux), length(duy));
    let lod = clamp(log2(max(major_len, 1.0)), 0.0, f32(max_mip));
    let mip = u32(floor(lod + 0.5));
    return sample_pbr_tex_nearest(atlas_specular_tex, col, row, uv_c, min(mip, max_mip));
}

/// W72: Sample mip-0 height (`atlas_normal_tex.a`, with LabPBR 1.3 `0 -> 1.0`) strictly clamped to the 16x16 tile.
fn sample_pbr_height_lod0(col: u32, row: u32, uv: vec2<f32>, voxel_snap: bool) -> f32 {
    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
    var raw_h = 1.0;
    if (voxel_snap) {
        raw_h = sample_pbr_tex_nearest(atlas_normal_tex, col, row, uv_c, 0u).a;
    } else {
        raw_h = sample_pbr_tex_bilinear(atlas_normal_tex, col, row, uv_c, 0u).a;
    }
    return select(raw_h, 1.0, raw_h < 0.002);
}

/// W71: Construct a deterministic orthonormal tangent-space basis (T, B, N) from a voxel face normal.
fn build_tangent_basis(n: vec3<f32>) -> mat3x3<f32> {
    let an = abs(n);
    var t_ref = vec3<f32>(1.0, 0.0, 0.0);
    var b_ref = vec3<f32>(0.0, 0.0, 1.0);
    if (an.y >= an.x && an.y >= an.z) {
        t_ref = vec3<f32>(1.0, 0.0, 0.0);
        b_ref = vec3<f32>(0.0, 0.0, select(-1.0, 1.0, n.y >= 0.0));
    } else if (an.x >= an.z) {
        t_ref = vec3<f32>(0.0, 0.0, select(1.0, -1.0, n.x >= 0.0));
        b_ref = vec3<f32>(0.0, -1.0, 0.0);
    } else {
        t_ref = vec3<f32>(select(-1.0, 1.0, n.z >= 0.0), 0.0, 0.0);
        b_ref = vec3<f32>(0.0, -1.0, 0.0);
    }
    let t = normalize(t_ref - n * dot(t_ref, n));
    let b_raw = b_ref - n * dot(b_ref, n) - t * dot(b_ref, t);
    let b = normalize(select(cross(n, t), b_raw, dot(b_raw, b_raw) > 1e-4));
    return mat3x3<f32>(t, b, n);
}

struct PomResult {
    uv: vec2<f32>,
    step_normal_ws: vec3<f32>,
    step_weight: f32,
    self_shadow: f32,
};

/// W72: Adaptive 8..16-step Parallax Occlusion Mapping (Voxel-POM & Relief-POM) + 4-step micro self-shadowing.
/// Strictly clamps every raymarch step inside `[0.001, 0.999]` of the current 16x16 atlas tile.
fn compute_pom_and_shadow(
    tile_idx: u32,
    base_uv: vec2<f32>,
    view_dir: vec3<f32>,
    sun_dir: vec3<f32>,
    tbn: mat3x3<f32>,
    dist: f32,
    pom_mode: u32,
) -> PomResult {
    var res: PomResult;
    res.uv = base_uv;
    res.step_normal_ws = tbn[2];
    res.step_weight = 0.0;
    res.self_shadow = 1.0;

    if (!OPT_POM_ENABLED || pom_mode == 0u || dist >= 20.0) {
        return res;
    }

    let pom_fade = 1.0 - smoothstep(14.0, 20.0, dist);
    if (pom_fade <= 0.005) {
        return res;
    }

    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let voxel_snap = pom_mode == 1u;

    // Early-out for flat height maps (glass, ice, water, flat tiles)
    let h_center = sample_pbr_height_lod0(col, row, base_uv, voxel_snap);
    let h_px = sample_pbr_height_lod0(col, row, base_uv + vec2<f32>(1.0 / 16.0, 0.0), voxel_snap);
    let h_py = sample_pbr_height_lod0(col, row, base_uv + vec2<f32>(0.0, 1.0 / 16.0), voxel_snap);
    if (h_center > 0.985 && h_px > 0.985 && h_py > 0.985) {
        return res;
    }

    // Transform view direction into tangent space (T, B, N)
    let v_ts = vec3<f32>(
        dot(view_dir, tbn[0]),
        dot(view_dir, tbn[1]),
        max(dot(view_dir, tbn[2]), 0.14),
    );
    let v_ts_n = normalize(v_ts);

    // Adaptive 8..16 step count: 8 steps head-on, up to 16 steps at grazing angles
    let num_steps = clamp(i32(round(mix(16.0, 8.0, abs(v_ts_n.z)))), 8, 16);
    let layer_depth = 1.0 / f32(num_steps);
    let pom_depth = 0.068 * pom_fade;
    let p_vec = (v_ts_n.xy / max(v_ts_n.z, 0.22)) * pom_depth;
    let delta_uv = p_vec * layer_depth;

    var cur_uv = clamp(base_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    var prev_uv = cur_uv;
    var cur_layer_h = 1.0;
    var cur_map_h = h_center;
    var prev_map_h = h_center;
    var hit = false;

    for (var i = 0; i < 16; i++) {
        if (i >= num_steps) {
            break;
        }
        if (cur_layer_h <= cur_map_h) {
            hit = true;
            break;
        }
        prev_uv = cur_uv;
        prev_map_h = cur_map_h;
        cur_uv = clamp(cur_uv - delta_uv, vec2<f32>(0.001), vec2<f32>(0.999));
        cur_layer_h -= layer_depth;
        cur_map_h = sample_pbr_height_lod0(col, row, cur_uv, voxel_snap);
    }

    var final_uv = cur_uv;
    var hit_h = cur_map_h;

    if (voxel_snap) {
        // Voxel-POM: stepped 16x16 texel micro-relief with crisp vertical side-wall normals on ledge hits
        if (hit && prev_map_h < cur_map_h - 0.04) {
            let prev_cell = floor(prev_uv * 16.0);
            let cur_cell = floor(cur_uv * 16.0);
            let cell_delta = prev_cell - cur_cell;
            if (abs(cell_delta.x) + abs(cell_delta.y) > 0.5) {
                var wall_ts = vec3<f32>(0.0, 0.0, 1.0);
                if (abs(cell_delta.x) >= abs(cell_delta.y)) {
                    wall_ts = vec3<f32>(sign(cell_delta.x), 0.0, 0.18);
                } else {
                    wall_ts = vec3<f32>(0.0, sign(cell_delta.y), 0.18);
                }
                res.step_normal_ws = normalize(tbn * normalize(wall_ts));
                res.step_weight = 0.82 * pom_fade;
            }
        }
        final_uv = clamp(cur_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    } else {
        // Relief-POM: 3-step binary search refinement between prev_uv and cur_uv for smooth depth
        var lo_uv = prev_uv;
        var hi_uv = cur_uv;
        var lo_layer = cur_layer_h + layer_depth;
        var hi_layer = cur_layer_h;
        for (var b = 0; b < 3; b++) {
            let mid_uv = (lo_uv + hi_uv) * 0.5;
            let mid_layer = (lo_layer + hi_layer) * 0.5;
            let mid_h = sample_pbr_height_lod0(col, row, mid_uv, false);
            if (mid_layer <= mid_h) {
                hi_uv = mid_uv;
                hi_layer = mid_layer;
                hit_h = mid_h;
            } else {
                lo_uv = mid_uv;
                lo_layer = mid_layer;
            }
        }
        final_uv = clamp(hi_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    }

    res.uv = final_uv;

    // 4-step fast POM micro self-shadowing along tangent-space sun direction
    let l_z = dot(sun_dir, tbn[2]);
    if (l_z > 0.04 && hit_h < 0.96) {
        let l_ts = vec3<f32>(dot(sun_dir, tbn[0]), dot(sun_dir, tbn[1]), l_z);
        let l_step_uv = (l_ts.xy / max(l_ts.z, 0.28)) * (pom_depth * 0.25);
        let l_step_h = (1.0 - hit_h) * 0.28;
        var s_uv = final_uv;
        var s_h = hit_h;
        var max_occ = 0.0;
        for (var s = 1; s <= 4; s++) {
            s_uv = clamp(s_uv + l_step_uv, vec2<f32>(0.001), vec2<f32>(0.999));
            s_h += l_step_h;
            let sample_h = sample_pbr_height_lod0(col, row, s_uv, voxel_snap);
            let occ = (sample_h - s_h) * (1.15 - f32(s) * 0.16);
            max_occ = max(max_occ, occ);
        }
        res.self_shadow = mix(1.0, clamp(1.0 - max_occ * 3.4, 0.26, 1.0), pom_fade);
    }

    return res;
}

/// W71: LabPBR 1.3 hardcoded metallic F0 reflectance table (G = 230..=255).
fn labpbr_metal_f0(g_u8: u32, albedo: vec3<f32>) -> vec3<f32> {
    switch g_u8 {
        case 230u: { return vec3<f32>(0.56, 0.57, 0.58); } // Iron
        case 231u: { return vec3<f32>(1.00, 0.78, 0.34); } // Gold
        case 232u: { return vec3<f32>(0.91, 0.92, 0.92); } // Aluminum
        case 233u: { return vec3<f32>(0.55, 0.56, 0.56); } // Chrome
        case 234u: { return vec3<f32>(0.95, 0.64, 0.54); } // Copper
        case 235u: { return vec3<f32>(0.63, 0.62, 0.64); } // Lead
        case 236u: { return vec3<f32>(0.67, 0.64, 0.58); } // Platinum
        case 237u: { return vec3<f32>(0.97, 0.96, 0.91); } // Silver
        default: { return clamp(mix(albedo, vec3<f32>(0.80), 0.25), vec3<f32>(0.04), vec3<f32>(1.0)); }
    }
}

/// W71: Trowbridge-Reitz GGX normal distribution function.
fn distribution_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = max(a * a, 1e-4);
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / (3.14159265 * denom * denom + 1e-5);
}

/// W71: Schlick-GGX geometry obstruction term.
fn geometry_schlick_ggx(ndotx: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) * 0.125;
    return ndotx / (ndotx * (1.0 - k) + k + 1e-5);
}

/// W71: Smith's combined geometry shadowing-masking function.
fn geometry_smith(ndotv: f32, ndotl: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(ndotv, roughness) * geometry_schlick_ggx(ndotl, roughness);
}

/// W71: Fresnel-Schlick reflectance approximation.
fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let p = pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
    return f0 + (vec3<f32>(1.0) - f0) * p;
}

/// W71: Roughness-attenuated Fresnel-Schlick for ambient IBL/sky reflections.
fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let p = pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * p;
}

/// F31: World-space receiver Normal Offset Bias scaled by cascade texel width and `sin(theta)`
/// to prevent shadow acne on steep/grazing voxel faces while preserving crisp contact shadows.
fn apply_shadow_normal_bias(world_pos: vec3<f32>, geom_n: vec3<f32>, ndotl: f32, texel_ws: f32) -> vec3<f32> {
    let cos_theta = clamp(ndotl, 0.0, 1.0);
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let normal_scale = 0.65 + 1.35 * sin_theta;
    return world_pos + geom_n * (texel_ws * normal_scale);
}

/// W73: 2-Cascade PCF shadow lookup (`layer = 0` Near 0..36m, `layer = 1` Far 36..200m).
fn sample_shadow_cascade(light_pos: vec4<f32>, layer: i32, ndotl: f32, frag_xy: vec2<f32>, radius_scale: f32) -> f32 {
    let proj = light_pos.xyz / max(light_pos.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z > 1.0 || proj.z < 0.0) {
        return 1.0;
    }
    // F31: Physically-based slope-scaled depth bias (`tan(theta)`) paired with world-space Normal
    // Offset Bias to eliminate grazing-angle shadow acne striping without Peter Panning detachment.
    let cos_theta = clamp(ndotl, 0.0, 1.0);
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    let slope = clamp(sin_theta / max(cos_theta, 0.08), 0.0, 4.0);
    let bias_const = select(0.00045, 0.00022, layer == 0);
    let bias_slope = select(0.00055, 0.00028, layer == 0);
    let bias_max = select(0.0028, 0.0014, layer == 0);
    let bias = clamp(bias_const + bias_slope * slope, bias_const, bias_max);
    let texel = (radius_scale * OPT_SHADOW_SOFTNESS) / 2048.0;
    // Interleaved Gradient Noise per-pixel angle rotation eliminates regular grid banding
    let ign = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715))));
    let ang = ign * 6.2831853;
    let s = sin(ang);
    let c = cos(ang);
    let rot = mat2x2<f32>(vec2<f32>(c, s), vec2<f32>(-s, c));
    let taps = array<vec2<f32>, 9>(
        vec2<f32>( 0.000,  0.000),
        vec2<f32>( 0.955, -0.181),
        vec2<f32>(-0.562,  0.808),
        vec2<f32>(-0.841, -0.521),
        vec2<f32>( 0.344,  0.918),
        vec2<f32>( 0.482, -0.785),
        vec2<f32>(-0.946,  0.224),
        vec2<f32>( 0.112,  0.468),
        vec2<f32>(-0.295, -0.372),
    );
    var sum = 0.0;
    for (var i = 0u; i < 9u; i++) {
        let offset = (rot * taps[i]) * texel;
        sum += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, layer, proj.z - bias);
    }
    let raw_shadow = sum / 9.0;
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let edge_fade = smoothstep(0.0, 0.06, edge);
    return mix(1.0, raw_shadow, edge_fade);
}

/// W73: Sample 1024x1024 near-range translucent colored shadow tint (stained glass, ice, slime, water).
fn sample_shadow_color(light_pos: vec4<f32>) -> vec3<f32> {
    if (!OPT_COLORED_SHADOWS) {
        return vec3<f32>(1.0);
    }
    let proj = light_pos.xyz / max(light_pos.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z > 1.0 || proj.z < 0.0) {
        return vec3<f32>(1.0);
    }
    let texel = 1.0 / 1024.0;
    var tint = textureSampleLevel(shadow_color_map, env_sampler_clamp, uv, 0.0).rgb * 0.40;
    tint += textureSampleLevel(shadow_color_map, env_sampler_clamp, uv + vec2<f32>( texel,  texel), 0.0).rgb * 0.15;
    tint += textureSampleLevel(shadow_color_map, env_sampler_clamp, uv + vec2<f32>(-texel,  texel), 0.0).rgb * 0.15;
    tint += textureSampleLevel(shadow_color_map, env_sampler_clamp, uv + vec2<f32>( texel, -texel), 0.0).rgb * 0.15;
    tint += textureSampleLevel(shadow_color_map, env_sampler_clamp, uv + vec2<f32>(-texel, -texel), 0.0).rgb * 0.15;
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let edge_fade = smoothstep(0.0, 0.06, edge);
    return mix(vec3<f32>(1.0), tint, edge_fade);
}


/// Procedural 16x16 pixel-aligned Minecraft block-breaking crack mask (stage 0..9).
fn break_crack_mask(uv: vec2<f32>, progress: f32) -> f32 {
    let cell = floor(uv * 16.0);
    let centered = (cell - vec2<f32>(7.5, 7.5)) / 7.5;
    let dist = length(centered);
    let angle = atan2(centered.y, centered.x);
    let spoke = abs(sin(angle * 4.0 + hash21(floor(cell * 0.5)) * 1.4));
    let jitter = hash21(cell) * 0.35;
    let crack_edge = progress * 1.35;
    if (dist < crack_edge && (spoke < 0.22 + progress * 0.25 || jitter < progress * 0.22)) {
        return 0.72;
    }
    return 0.0;
}

/// Deterministic Vanilla biome tint lookup matching `rc-data/src/biomes.rs`.
fn sample_biome_rgb(wx: f32, wz: f32, channel: u32) -> vec3<f32> {
    // 0 = Plains, 1 = Forest, 2 = Desert, 3 = Taiga, 4 = PaleGarden (1.21.4)
    var b_id = 0u;
    if (abs(wx) >= 18.0 || abs(wz) >= 18.0) {
        let fx = wx * 0.022;
        let fz = wz * 0.022;
        let temp = sin(fx) * 0.65 + cos(fz * 0.8 + 1.1) * 0.35;
        let humid = cos(fx * 0.7 - 0.9) * 0.55 + sin(fz * 1.1) * 0.45;
        if (temp > 0.42 && humid < 0.10) {
            b_id = 2u;
        } else if (humid > 0.55 && temp > -0.10 && temp < 0.25) {
            b_id = 4u;
        } else if (humid > 0.25) {
            b_id = 1u;
        } else if (temp < -0.35) {
            b_id = 3u;
        }
    }
    if (channel == 1u) {
        // Exact Mojang grass.png hex colors converted to linear RGB
        switch b_id {
            case 1u: { return vec3<f32>(0.192, 0.530, 0.104); } // Forest (#79C05A)
            case 2u: { return vec3<f32>(0.525, 0.478, 0.092); } // Desert (#BFB755)
            case 3u: { return vec3<f32>(0.240, 0.478, 0.227); } // Taiga  (#86B783)
            case 4u: { return vec3<f32>(0.1845, 0.2232, 0.1683); } // Pale Garden (#778272)
            default: { return vec3<f32>(0.283, 0.511, 0.100); } // Plains (#91BD59)
        }
    } else if (channel == 2u) {
        // Exact Mojang foliage.png hex colors converted to linear RGB
        switch b_id {
            case 1u: { return vec3<f32>(0.114, 0.422, 0.036); } // Forest (#59AE30)
            case 2u: { return vec3<f32>(0.424, 0.384, 0.030); } // Desert (#AEA42A)
            case 3u: { return vec3<f32>(0.148, 0.340, 0.120); } // Taiga  (#68A464)
            case 4u: { return vec3<f32>(0.2423, 0.2664, 0.1812); } // Pale Garden (#878D76)
            default: { return vec3<f32>(0.138, 0.435, 0.032); } // Plains lush oak foliage
        }
    } else {
        // Exact Mojang Overworld water hex colors converted to linear RGB (#3F76E4 -> 0.050, 0.181, 0.776)
        switch b_id {
            case 1u: { return vec3<f32>(0.050, 0.181, 0.776); } // Forest (#3F76E4 exact linear)
            case 2u: { return vec3<f32>(0.044, 0.235, 0.720); } // Desert (#32A598-blend)
            case 3u: { return vec3<f32>(0.036, 0.145, 0.650); } // Taiga  (#287082-deep)
            case 4u: { return vec3<f32>(0.1812, 0.2462, 0.3372); } // Pale Garden (#76889D)
            default: { return vec3<f32>(0.050, 0.181, 0.776); } // Plains (#3F76E4 exact linear)
        }
    }
}

/// 5x5 Vanilla cross-chunk Biome Blend box-filter evaluated smoothly at vertex positions.
fn sample_blended_biome_tint(wx: f32, wz: f32, channel: u32) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    for (var dz = -2; dz <= 2; dz++) {
        for (var dx = -2; dx <= 2; dx++) {
            acc += sample_biome_rgb(wx + f32(dx) * 2.0, wz + f32(dz) * 2.0, channel);
        }
    }
    return acc / 25.0;
}

@vertex
fn vs_main(input: VsIn) -> VsOut {
    let ao_level = (input.word0 >> 30u) & 0x03u;
    let uv_out = vec2<f32>(
        f32(input.word1 & 0x1FFu),
        f32((input.word1 >> 9u) & 0x1FFu),
    ) * (1.0 / 256.0);
    let normal = decode_oct_normal((input.word1 >> 18u) & 0x3FFFu);
    let tex_id = input.word2 & 0xFFFFu;
    let mat_flags = ((input.word2 >> 16u) & 0x07u) | (((input.word2 >> 27u) & 0x1Fu) << 3u) | (((input.word3 >> 24u) & 0xFFu) << 8u);
    let block_l = f32((input.word2 >> 19u) & 0x0Fu) / 15.0;
    let sky_l = f32((input.word2 >> 23u) & 0x0Fu) / 15.0;
    let vert_rgb = vec3<f32>(
        f32(input.word3 & 0xFFu),
        f32((input.word3 >> 8u) & 0xFFu),
        f32((input.word3 >> 16u) & 0xFFu),
    ) * (1.0 / 255.0);
    let vert_tint = pow(vert_rgb, vec3<f32>(2.2));

    var world_pos = decode_local_pos(input.word0) + input.section_offset.xyz;

    let tint_mode_v = (mat_flags >> 1u) & 3u;
    let is_wind_v = (mat_flags & 0x80u) != 0u;
    let is_emissive_v = (mat_flags & 0x08u) != 0u;
    let is_water_v = tint_mode_v == 3u;
    let extra_v = (mat_flags >> 8u) & 0xFFu;

    // W19: All vertex wind & water ripple animations strictly require shader-pack mode (`shader_params.x >= 0.5`);
    // pure Vanilla mode (`shader_params.x < 0.5`) stays 100% static pixel-faithful.
    if (globals.shader_params.x >= 0.5) {
        let t = globals.sun_dir_time.w;
        let storm_scale = 1.0 + clamp(globals.weather_params.x, 0.0, 1.0) * 0.8; // up to 1.8x in storms
        if (is_water_v && normal.y > 0.7) {
            world_pos.y += sin(t * 2.4 + world_pos.x * 1.1 + world_pos.z * 0.9) * (0.020 * OPT_WATER_WAVE);
        } else if (OPT_FOLIAGE_WIND && ((globals.render_meta.y >> 14u) & 1u) == 0u && is_wind_v && !is_water_v && (extra_v & 0x80u) == 0u) {
            let wind_mode = (extra_v >> 5u) & 3u;
            if (wind_mode == 3u) {
                // Tree leaves: high-frequency, small-amplitude branch flutter (1.8x in storms)
                let phase = world_pos.x * 1.35 + world_pos.z * 1.15 + world_pos.y * 0.95;
                let freq = 3.2 * storm_scale;
                let amp = 0.018 * storm_scale;
                world_pos.x += sin(t * freq + phase) * amp;
                world_pos.y += sin(t * (freq * 0.85) + phase * 1.3) * (amp * 0.45);
                world_pos.z += cos(t * (freq * 0.92) + phase * 1.1) * (amp * 0.85);
            } else if (wind_mode == 2u) {
                if (tint_mode_v == 1u) {
                    // Floating lily pad: gentle vertical bob matching shader-pack water surface wave
                    world_pos.y += sin(t * 2.4 + world_pos.x * 1.1 + world_pos.z * 0.9) * 0.018;
                } else {
                    // Ceiling-anchored hanging vines, pale hanging moss & hanging lanterns: gentle tip pendulum
                    let phase = world_pos.x * 0.75 + world_pos.z * 0.65 + world_pos.y * 0.40;
                    let freq = 1.75 * storm_scale;
                    let amp = 0.030 * storm_scale;
                    world_pos.x += sin(t * freq + phase) * amp;
                    world_pos.z += cos(t * (freq * 0.88) + phase * 1.15) * (amp * 0.82);
                }
            } else if (is_emissive_v) {
                // Ground-rooted fire / soul_fire top vertices: rapid organic flame flicker
                let phase = world_pos.x * 2.7 + world_pos.z * 2.3 + world_pos.y * 1.8;
                world_pos.x += sin(t * 7.5 + phase) * 0.024;
                world_pos.z += cos(t * 6.8 + phase * 1.2) * 0.024;
            } else {
                // Ground-rooted flora, crops, seagrass, lower tall plants (wind_mode 0 -> 1.0x)
                // and tall-plant upper-half top vertices (wind_mode 1 -> 1.65x) using continuous world-height phase
                let bend_mult = select(1.0, 1.65, wind_mode == 1u);
                let phase = world_pos.x * 0.70 + world_pos.z * 0.55 + world_pos.y * 0.32;
                let freq = 2.05 * storm_scale;
                let amp = 0.038 * storm_scale * bend_mult;
                world_pos.x += sin(t * freq + phase) * amp;
                world_pos.z += cos(t * (freq * 0.84) + phase * 1.18) * (amp * 0.78);
            }
        }
    }

    let delta_cam = world_pos - globals.camera_pos.xyz;
    // Exact Mojang Cylindrical Fog — 1.21.11 Nether fixed 10..96 block fog range & End fog range
    let cyl_dist = max(length(delta_cam.xz), abs(delta_cam.y));
    let ow_fog_end = max(globals.fog_cloud_params.x, 32.0);
    let ow_fog_start = max(ow_fog_end * 0.72, ow_fog_end - 24.0);
    let fog_start = select(select(ow_fog_start, 10.0, (globals.render_meta.y & 0xFFu) == 1u), 36.0, (globals.render_meta.y & 0xFFu) == 2u);
    let fog_end = select(select(ow_fog_end, 96.0, (globals.render_meta.y & 0xFFu) == 1u), 116.0, (globals.render_meta.y & 0xFFu) == 2u);

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4<f32>(world_pos, 1.0);
    out.tex_id = tex_id;
    out.normal = normal;
    out.uv = uv_out;
    out.ao = select(1.0, vanilla_ao_curve(ao_level), ((globals.render_meta.y >> 15u) & 1u) == 0u);
    out.fog = smoothstep(fog_start, fog_end, cyl_dist);
    out.world_pos = world_pos;
    out.light_pos = globals.light_view_proj * vec4<f32>(world_pos + normal * (72.0 / 2048.0), 1.0);
    // W17: Prioritize per-vertex cross-chunk blended biome RGB8 baked in word3 (avoiding double-tinting
    // with coarse per-section uniforms); fall back to section/procedural tint only when word3 is 0x00FFFFFF.
    let has_vertex_biome = (input.word3 & 0x00FFFFFFu) != 0x00FFFFFFu;
    var b_tint = vec3<f32>(1.0);
    if (has_vertex_biome) {
        b_tint = vert_tint;
    } else {
        let has_server_biome = input.section_offset.w > 0.5;
        if (tint_mode_v == 1u && normal.y > -0.7) {
            b_tint = select(
                sample_blended_biome_tint(world_pos.x, world_pos.z, 1u),
                input.section_grass_tint.rgb,
                has_server_biome,
            );
        } else if (tint_mode_v == 2u) {
            b_tint = select(
                sample_blended_biome_tint(world_pos.x, world_pos.z, 2u),
                input.section_foliage_tint.rgb,
                has_server_biome,
            );
        } else if (tint_mode_v == 3u) {
            b_tint = select(
                sample_blended_biome_tint(world_pos.x, world_pos.z, 3u),
                input.section_water_tint.rgb,
                has_server_biome,
            );
        }
    }
    out.mat_flags = mat_flags;
    out.light_levels = vec2<f32>(sky_l, block_l);
    out.biome_tint = b_tint;
    return out;
}

@fragment
fn fs_main(input: VsOut) -> @location(0) vec4<f32> {
    let pbr_mode = globals.shader_params.x > 0.5;
    let night_vision = globals.shader_params.y;
    let uw = clamp(globals.shader_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let time = globals.sun_dir_time.w;

    var n = normalize(input.normal);
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let view_vec = globals.camera_pos.xyz - input.world_pos;
    let dist = length(view_vec);
    let view_dir = view_vec / max(dist, 0.0001);
    let day = smoothstep(-0.20, 0.24, sun_dir.y);
    let sunset = smoothstep(0.38, -0.02, abs(sun_dir.y - 0.03)) * smoothstep(-0.22, 0.0, sun_dir.y);

    let is_direct = (input.mat_flags & 1u) != 0u;
    let tint_mode = (input.mat_flags >> 1u) & 3u;
    let is_emissive = (input.mat_flags & 0x08u) != 0u;
    let is_cross_plant = (input.mat_flags & 0x10u) != 0u;
    let is_portal = (input.mat_flags & 0x20u) != 0u;
    let is_cutout = (input.mat_flags & 0x40u) != 0u;
    let is_water = tint_mode == 3u;

    let tile_idx = resolve_tile(input.tex_id, is_direct);
    let fluid_extra = (input.mat_flags >> 8u) & 0xFFu;
    let is_flowing_fluid = (fluid_extra & 0x80u) != 0u;
    var sample_uv = input.uv;
    if (is_flowing_fluid) {
        let flow_speed = select(0.24, 0.72, is_water); // Viscous lava vs brisk water
        let flow_step = fract(time * flow_speed);
        if ((fluid_extra & 0x40u) != 0u) {
            // Vertical waterfall / lavafall side wall: flow strictly downward (+V = -Y)
            sample_uv = vec2<f32>(input.uv.x, fract(input.uv.y - flow_step));
        } else {
            // Sloped flowing top surface: rotate UV along downhill flow vector atan2(fz, fx)
            let angle = f32(fluid_extra & 0x3Fu) * (6.2831853 / 64.0);
            let ca = cos(angle);
            let sa = sin(angle);
            let p = input.uv - vec2<f32>(0.5);
            let rot_u = (-sa * p.x + ca * p.y) + 0.5;
            let rot_v = (ca * p.x + sa * p.y) + 0.5;
            sample_uv = vec2<f32>(fract(rot_u), fract(rot_v - flow_step));
        }
    }
    let uv_base_c = clamp(sample_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let texel_pos_base = uv_base_c * 16.0;
    var dux = dpdx(texel_pos_base);
    var duy = dpdy(texel_pos_base);
    dux = select(dux, dux - sign(dux) * 16.0, abs(dux) > vec2<f32>(8.0));
    duy = select(duy, duy - sign(duy) * 16.0, abs(duy) > vec2<f32>(8.0));

    // W72: Near-field POM raymarch on solid opaque blocks in shader mode before albedo & PBR sampling
    let pom_mode = (globals.render_meta.y >> 21u) & 0x3u;
    let geom_n = n;
    let tbn = build_tangent_basis(geom_n);
    var pom_res: PomResult;
    pom_res.uv = sample_uv;
    pom_res.step_normal_ws = geom_n;
    pom_res.step_weight = 0.0;
    pom_res.self_shadow = 1.0;
    if (pbr_mode && pom_mode > 0u && !is_water && !is_cutout && !is_cross_plant && !is_portal && !is_flowing_fluid && dist < 20.0) {
        pom_res = compute_pom_and_shadow(tile_idx, sample_uv, view_dir, sun_dir, tbn, dist, pom_mode);
        sample_uv = pom_res.uv;
    }

    let tex_sample = sample_atlas_tile_with_derivs(tile_idx, sample_uv, dux, duy);
    let alpha_fw = fwidth(tex_sample.a);

    if (is_cutout && !is_water) {
        // Derivative-adaptive cutout threshold with subtle IGN dither to prevent hard-discard shimmering at distance
        let cutout_ign = fract(52.9829189 * fract(dot(input.clip_pos.xy, vec2<f32>(0.06711056, 0.00583715))));
        let dist_relax = min(dist * 0.0025, 0.12);
        let dither = (cutout_ign - 0.5) * min(alpha_fw * 0.55, 0.16);
        let cutout_thresh = clamp(0.45 - dist_relax + dither, 0.22, 0.62);
        if (tex_sample.a < cutout_thresh) {
            discard;
        }
    }

    // Linear-space 5x5 cross-chunk Vanilla BiomeBlend tints (atlas_tex is Rgba8UnormSrgb -> linear RGB)
    let is_grass_side = (tint_mode == 1u) && !is_cutout && (abs(n.y) < 0.7);
    let is_grass_bottom = (tint_mode == 1u) && !is_cutout && (n.y < -0.7);
    var base = select(tex_sample.rgb * input.biome_tint, tex_sample.rgb, is_grass_bottom);
    if (is_grass_side) {
        // `grass_block_side.png` has pre-tinted green overhang pixels (g > r * 1.25) over untinted dirt.
        // Recover neutral grayscale luminance for only the grass overhang texels before applying biome_tint!
        let is_grass_px = tex_sample.g > tex_sample.r * 1.25;
        let side_grass_luma = clamp(tex_sample.g * 0.80, 0.0, 1.0);
        base = select(tex_sample.rgb, vec3<f32>(side_grass_luma) * input.biome_tint, is_grass_px);
    }

    if (is_portal) {
        // Discrete Vanilla .mcmeta 1-tick (20 Hz) 16x16 pixel-stepped Nether Portal swirl
        let p_frame = floor(time * 20.0);
        let p_cell = floor(input.uv * 16.0);
        let swirl = 0.72 + 0.28 * sin(p_frame * 0.35 + p_cell.x * 0.75 + p_cell.y * 0.65);
        base = mix(vec3<f32>(0.54, 0.14, 0.92), base, 0.45) * swirl;
    }
    if (is_water && pbr_mode) {
        base *= vec3<f32>(0.85, 1.16, 0.88);
    }

    // 10-stage Vanilla Minecraft destroy_stage_0..9.png crack overlay on the currently mined block.
    // Uses world-space dominant-axis projection so rotated faces (wall torches, ascending rails, lecterns),
    // cropped slab/stair risers & treads, and diagonal cross plants align with crisp 1:1 pixel density.
    if (globals.break_block.w > 0.5 && globals.weather_params.z > 0.01) {
        let cell = floor(input.world_pos - n * 0.002);
        let diff = abs(cell - globals.break_block.xyz);
        if (diff.x < 0.5 && diff.y < 0.5 && diff.z < 0.5) {
            let an = abs(n);
            let lp = fract(input.world_pos - n * 0.0005);
            var crack_uv = vec2<f32>(lp.x, 1.0 - lp.y);
            if (an.y >= an.x && an.y >= an.z) {
                crack_uv = vec2<f32>(lp.x, lp.z);
            } else if (an.x >= an.z) {
                crack_uv = vec2<f32>(lp.z, 1.0 - lp.y);
            }
            crack_uv = clamp(crack_uv, vec2<f32>(0.001), vec2<f32>(0.999));
            let stage_code = u32(globals.break_block.w + 0.5);
            if (stage_code > 1u) {
                let crack_tile = stage_code - 2u;
                let crack_cols = globals.render_meta.x;
                let c_col = crack_tile % crack_cols;
                let c_row = crack_tile / crack_cols;
                let c_px = vec2<i32>(
                    i32(c_col * 16u) + clamp(i32(floor(crack_uv.x * 16.0)), 0, 15),
                    i32(c_row * 16u) + clamp(i32(floor(crack_uv.y * 16.0)), 0, 15),
                );
                let crack_tex = textureLoad(atlas_tex, c_px, 0);
                base = mix(base, base * crack_tex.rgb * 0.30, crack_tex.a * 0.96);
            } else {
                let crack = break_crack_mask(crack_uv, globals.weather_params.z);
                base = mix(base, vec3<f32>(0.03, 0.03, 0.03), crack);
            }
        }
    }

    // Mojang 16-level non-linear lightmap brightness curve (smoothly interpolated per vertex!)
    let hand_lvl = f32((globals.render_meta.y >> 16u) & 0xFu) / 15.0;
    let hand_is_soul = ((globals.render_meta.y >> 20u) & 1u) != 0u;
    let hand_radius = max(hand_lvl * 14.5, 0.001);
    let hand_atten = select(
        0.0,
        pow(clamp(1.0 - dist / hand_radius, 0.0, 1.0), 1.85) * hand_lvl * (0.45 + 0.55 * max(dot(n, view_dir), 0.0)),
        hand_lvl > 0.01,
    );
    let sky_curve = vanilla_light_curve(input.light_levels.x);
    let blk_curve = vanilla_light_curve(max(input.light_levels.y, hand_atten * 0.92));
    let face_shade = vanilla_face_shade(n);

    var shaded = vec3<f32>(0.0);
    var alpha = select(1.0, tex_sample.a, !is_cutout && !is_water && !is_portal);

    if (!pbr_mode) {
        // =====================================================================
        // 1:1 MOJANG JAVA EDITION 1.21.4 LightTexture.java & VANILLA RENDERING
        // =====================================================================
        // 1. Sky brightness scale & Overworld color shift (day -> rose sunset -> cool moonlit night)
        let sky_scale = mix(0.055, 1.0, day) * (1.0 - rain * 0.28);
        let sky_day_col = mix(vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.76, 0.80, 0.86), rain * 0.75);
        let sky_night_col = vec3<f32>(0.42, 0.54, 0.92);
        var sky_col = mix(sky_night_col, sky_day_col, day);
        sky_col = mix(sky_col, vec3<f32>(1.06, 0.82, 0.66), sunset * 0.45 * (1.0 - rain * 0.75));
        let sky_rgb = sky_col * (sky_curve * sky_scale);

        // 2. Exact Mojang LightTexture.java blocklight polynomial + Beta 1.8 subtle warm torch flicker
        let torch_flicker = 1.0 + (sin(time * 7.3) * 0.014 + sin(time * 13.7) * 0.008) * step(0.02, blk_curve);
        let v = clamp(blk_curve * torch_flicker, 0.0, 1.0);
        let blk_srgb = vec3<f32>(
            v,
            v * ((v * 0.56 + 0.44) * 0.56 + 0.44),
            v * (v * v * 0.52 + 0.34),
        );
        let blk_rgb = pow(clamp(blk_srgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.85)) * vec3<f32>(1.12, 0.86, 0.50);

        // 3. Dimension-accurate Mojang Lightmap (Overworld vs Nether vs The End)
        var lightmap = vec3<f32>(0.0);
        if ((globals.render_meta.y & 0xFFu) == 1u) {
            // Nether: no skylight, warm crimson-amber ambient (ambientLight = 0.1) + golden blocklight
            let nether_amb = vec3<f32>(0.38, 0.24, 0.22);
            lightmap = clamp(nether_amb + blk_rgb * 0.92, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if ((globals.render_meta.y & 0xFFu) == 2u) {
            // The End: no skylight, cool pale-lavender ambient + crisp blocklight
            let end_amb = vec3<f32>(0.42, 0.38, 0.52);
            lightmap = clamp(end_amb + blk_rgb * 0.88, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            // Drive torch warmth from effective skylight (sky_curve * sky_scale) so outdoor night & cave torches both glow warm golden
            let eff_sky = sky_curve * sky_scale;
            let dark_env = 1.0 - smoothstep(0.06, 0.36, eff_sky);
            let torch_warmth = mix(vec3<f32>(1.0), vec3<f32>(1.18, 0.92, 0.62), dark_env * smoothstep(0.02, 0.55, blk_curve));
            lightmap = clamp(sky_rgb + blk_rgb * torch_warmth * (1.0 - sky_rgb * 0.40), vec3<f32>(0.0), vec3<f32>(1.0));
            lightmap = mix(lightmap, vec3<f32>(0.68, 0.70, 0.75), 0.010); // Moody Mojang cave ambient floor
        }
        let inv_lm = vec3<f32>(1.0) - lightmap;
        let not_gamma = vec3<f32>(1.0) - inv_lm * inv_lm * inv_lm * inv_lm;
        let gamma_t = clamp((globals.shader_params.w - 0.78) / 0.44, 0.0, 1.0);
        lightmap = mix(lightmap, not_gamma, gamma_t); // Exact Vanilla Brightness slider gamma response (0.0..=1.0)
        lightmap = mix(lightmap, vec3<f32>(0.97, 0.98, 1.0), clamp(night_vision, 0.0, 1.0) * 0.88);
        if ((globals.render_meta.y & 0xFFu) == 0u) {
            lightmap += vec3<f32>(0.78, 0.86, 1.0) * thunder * sky_curve;
        }

        // Emissive fullbright & cross-plant unshaded flags come directly from BlockProps vertex bits
        let extra_flags = (input.mat_flags >> 8u) & 0xFFu;
        if (is_emissive) {
            let soul_flame = ((extra_flags & 0x80u) == 0u) && ((extra_flags & 0x02u) != 0u);
            let emissive_floor = select(vec3<f32>(1.0, 0.96, 0.88), vec3<f32>(0.76, 0.98, 1.0), soul_flame);
            lightmap = max(lightmap, emissive_floor);
            shaded = base * lightmap;
        } else if (is_cross_plant) {
            shaded = base * lightmap * 0.94 * mix(input.ao, 1.0, 0.45);
        } else {
            let eff_face = select(face_shade, vanilla_face_shade_nether(n), (globals.render_meta.y & 0xFFu) == 1u);
            shaded = base * lightmap * eff_face * input.ao;
        }

        if (is_water) {
            // Authentic Vanilla #3F76E4 translucent water with subtle sun specular glint & Fresnel depth
            let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 3.0);
            let ripple = 0.97 + 0.03 * sin(input.world_pos.x * 3.1 + input.world_pos.z * 2.7 + time * 2.4);
            let half_v = normalize(sun_dir + view_dir);
            let sun_glint = pow(max(dot(n, half_v), 0.0), 96.0) * day * (1.0 - rain * 0.7) * 0.34;
            let water_rich = vec3<f32>(0.96, 1.00, 1.02);
            let grazing_blue = vec3<f32>(0.18, 0.40, 0.88) * mix(0.05, 1.0, day);
            shaded = mix(shaded * water_rich * ripple, grazing_blue, fresnel * 0.16)
                + vec3<f32>(1.0, 0.96, 0.86) * sun_glint;
            alpha = mix(0.74, 0.88, fresnel);
        }
    } else {
        // =====================================================================
        // PLUGGABLE SHADER PACK PIPELINE (W71 LabPBR Cook-Torrance GGX + W72 POM)
        // =====================================================================
        let dim_id = globals.render_meta.y & 0xFFu;
        let sky_factor = select(clamp(sky_curve, 0.012, 1.0), 0.0, dim_id != 0u);

        // W71: Decode LabPBR 1.3 normal/AO/height (`atlas_normal_tex`) & specular (`atlas_specular_tex`)
        var pbr_ao = 1.0;
        var pbr_smoothness = 0.15;
        var pbr_roughness = 0.72;
        var pbr_metallic = 0.0;
        var pbr_f0 = vec3<f32>(0.04);
        var pbr_porosity = 0.35;
        var pbr_sss = 0.0;
        var pbr_emission = 0.0;

        if (is_water) {
            let wp = input.world_pos.xz;
            let w1 = sin(wp.x * 2.5 + time * 2.1) * cos(wp.y * 2.0 - time * 1.6);
            let w2 = sin((wp.x - wp.y) * 4.1 - time * 2.8);
            let w3 = cos((wp.x * 1.7 + wp.y * 2.9) * 2.2 + time * 1.9);
            let bump = vec3<f32>((w1 * 0.085 + w2 * 0.040 + w3 * 0.025) * OPT_WATER_WAVE, 1.0, ((w1 - w2) * 0.072 + w3 * 0.028) * OPT_WATER_WAVE);
            n = normalize(mix(n, normalize(bump), 0.88));
            pbr_smoothness = 0.96;
            pbr_roughness = 0.05;
            pbr_f0 = vec3<f32>(0.02);
        } else {
            let n_tex = sample_pbr_normal_tile(tile_idx, sample_uv, dux, duy);
            let s_tex = sample_pbr_specular_tile(tile_idx, sample_uv, dux, duy);

            // Reconstruct tangent-space normal & transform via TBN to world space
            let n_xy = n_tex.rg * 2.0 - vec2<f32>(1.0);
            let n_z = sqrt(max(1.0 - dot(n_xy, n_xy), 0.0));
            let n_ts = normalize(vec3<f32>(n_xy, max(n_z, 0.15)));
            // Attenuate normal strength gently at far distances to avoid sub-pixel sparkle
            let normal_fade = 1.0 - smoothstep(24.0, 56.0, dist);
            let n_mapped = normalize(tbn * n_ts);
            n = normalize(mix(geom_n, n_mapped, 0.85 * normal_fade));
            if (pom_res.step_weight > 0.01) {
                n = normalize(mix(n, pom_res.step_normal_ws, pom_res.step_weight));
            }
            pbr_ao = mix(1.0, clamp(n_tex.b, 0.55, 1.0), normal_fade);

            // LabPBR 1.3 Specular channel decode
            pbr_smoothness = clamp(s_tex.r, 0.0, 1.0);
            let one_minus_s = 1.0 - pbr_smoothness;
            pbr_roughness = clamp(one_minus_s * one_minus_s, 0.045, 0.98);

            let g_u8 = u32(round(s_tex.g * 255.0));
            if (g_u8 >= 230u) {
                pbr_metallic = 1.0;
                pbr_f0 = labpbr_metal_f0(g_u8, base);
            } else {
                pbr_metallic = 0.0;
                let f0_scalar = clamp(s_tex.g, 0.02, 0.25);
                pbr_f0 = vec3<f32>(f0_scalar);
            }

            let b_u8 = u32(round(s_tex.b * 255.0));
            if (b_u8 <= 64u) {
                pbr_porosity = f32(b_u8) / 64.0;
                pbr_sss = 0.0;
            } else {
                pbr_porosity = 0.0;
                pbr_sss = f32(b_u8 - 65u) / 190.0;
            }

            let a_u8 = u32(round(s_tex.a * 255.0));
            pbr_emission = select(f32(a_u8) / 254.0, 0.0, a_u8 >= 255u);
        }

        // Rain wetness driven by LabPBR porosity: porous stone/dirt darkens when wet, smooth surfaces get glossy puddle sheen
        var rain_wetness = 0.0;
        if (!is_water && rain > 0.05 && geom_n.y > 0.5 && sky_factor > 0.78) {
            let puddle = smoothstep(0.38, 0.74, value_noise(input.world_pos.xz * 0.65));
            rain_wetness = rain * clamp(0.35 + 0.65 * puddle, 0.0, 1.0);
            // Porous absorption darkening + roughness reduction
            base *= 1.0 - pbr_porosity * rain_wetness * 0.32;
            let wet_gloss = rain_wetness * (1.0 - pbr_porosity * 0.55);
            pbr_smoothness = mix(pbr_smoothness, 0.94, wet_gloss);
            pbr_roughness = mix(pbr_roughness, 0.06, wet_gloss);
            pbr_f0 = mix(pbr_f0, max(pbr_f0, vec3<f32>(0.035)), rain_wetness * (1.0 - pbr_metallic));
        }

        let ndotl_geom = max(dot(geom_n, sun_dir), 0.0);
        let ndotl = max(dot(n, sun_dir), 0.0);
        let ndotv = max(dot(n, view_dir), 0.001);
        // W73 + F31: 2-Cascade Shadow Maps (Near 0..36m pixel-locked + Far 36..200m distant landscape)
        // with per-cascade world-space Normal Offset Bias and 30..36m smooth blend.
        let snapped_world = floor(input.world_pos * 16.0 + 0.5) / 16.0;
        let shadow_pos_near = apply_shadow_normal_bias(snapped_world, geom_n, ndotl_geom, 72.0 / 2048.0);
        let shadow_pos_far = apply_shadow_normal_bias(snapped_world, geom_n, ndotl_geom, 400.0 / 2048.0);
        let snapped_light_near = globals.light_view_proj * vec4<f32>(shadow_pos_near, 1.0);
        let snapped_light_far = globals.light_view_proj_far * vec4<f32>(shadow_pos_far, 1.0);
        let cascade_blend = smoothstep(30.0, 36.0, dist);
        var map_shadow = 1.0;
        var shadow_tint = vec3<f32>(1.0);
        if (dim_id == 0u) {
            if (dist < 36.5) {
                let near_s = sample_shadow_cascade(snapped_light_near, 0, ndotl_geom, input.clip_pos.xy, 1.25);
                if (cascade_blend > 0.001) {
                    let far_s = sample_shadow_cascade(snapped_light_far, 1, ndotl_geom, input.clip_pos.xy, 1.65);
                    map_shadow = mix(near_s, far_s, cascade_blend);
                } else {
                    map_shadow = near_s;
                }
                let is_translucent_self = is_water || is_portal || (!is_cutout && alpha < 0.98);
                if (!is_translucent_self) {
                    let raw_tint = sample_shadow_color(snapped_light_near);
                    shadow_tint = mix(raw_tint, vec3<f32>(1.0), cascade_blend);
                }
            } else {
                map_shadow = sample_shadow_cascade(snapped_light_far, 1, ndotl_geom, input.clip_pos.xy, 1.65);
            }
        }
        let shadow = map_shadow * pom_res.self_shadow;

        // Hemisphere sky ambient + dimension-accurate Nether/End atmosphere
        let face_readability = mix(0.75, 1.0, face_shade);
        let sky_hemi_day = mix(0.34, 0.58, n.y * 0.5 + 0.5) * vec3<f32>(0.80, 0.90, 1.08);
        let sky_hemi_night = mix(0.05, 0.13, n.y * 0.5 + 0.5) * vec3<f32>(0.42, 0.58, 1.02);
        var ambient = mix(sky_hemi_night, sky_hemi_day, day * (1.0 - rain * 0.45)) * sky_factor * face_readability;
        if (dim_id == 1u) {
            let lava_bounce = mix(0.42, 0.24, n.y * 0.5 + 0.5);
            ambient = vec3<f32>(0.54, 0.24, 0.18) * lava_bounce * face_readability;
        } else if (dim_id == 2u) {
            let void_hemi = mix(0.30, 0.48, n.y * 0.5 + 0.5);
            ambient = vec3<f32>(0.40, 0.34, 0.56) * void_hemi * face_readability;
        } else {
            ambient += vec3<f32>(0.012, 0.014, 0.020) * (1.0 - sky_factor);
        }
        let bounce = max(-n.y, 0.0) * 0.10 * day * sky_factor * vec3<f32>(0.92, 0.82, 0.65);
        // 1.21.6+ Vibrant Visuals Animated Underwater Caustics on sunlit submerged terrain
        var caustics = vec3<f32>(0.0);
        // P2-F2-01: Gate caustics on actual underwater blend (supports high-altitude lakes & prevents dry cave caustics).
        if (!is_water && dim_id == 0u && globals.shader_params.z > 0.05 && sky_factor > 0.35 && day > 0.15) {
            let cp = input.world_pos.xz * 1.85;
            let c1 = sin(cp.x + time * 1.8 + sin(cp.y * 0.9 - time * 1.2));
            let c2 = cos(cp.y * 1.1 - time * 1.5 + cos(cp.x * 0.8 + time * 1.4));
            let caustic_val = pow(clamp((c1 * c2) * 0.5 + 0.5, 0.0, 1.0), 3.0);
            caustics = vec3<f32>(0.18, 0.30, 0.36) * caustic_val * day * sky_factor * map_shadow * max(n.y, 0.2);
        }
        ambient += caustics + bounce;

        // Warm Torch / Glowstone block light + dynamic handheld torch/soul-lantern glow
        let flicker = 0.96 + 0.04 * sin(time * 7.5 + input.world_pos.x * 1.7 + input.world_pos.z * 1.3);
        let cave_boost = mix(1.28, 1.0, smoothstep(0.05, 0.45, sky_factor * day));
        let torch_tint = mix(vec3<f32>(1.26, 0.68, 0.28), vec3<f32>(1.20, 0.95, 0.70), blk_curve);
        let hand_tint = select(vec3<f32>(1.28, 0.76, 0.34), vec3<f32>(0.36, 0.92, 1.15), hand_is_soul);
        let hand_glow = hand_tint * hand_atten * flicker * 0.95 * cave_boost;
        let torch_light = torch_tint * blk_curve * flicker * 1.26 * cave_boost + hand_glow;

        ambient += vec3<f32>(0.54, 0.58, 0.66) * night_vision;

        let sun_col = mix(
            vec3<f32>(1.15, 0.56, 0.26),
            vec3<f32>(1.14, 1.02, 0.86),
            smoothstep(0.0, 0.42, sun_dir.y),
        );
        let sun_strength = 1.15 * (1.0 - rain * 0.72);
        let sun_radiance = sun_col * shadow_tint * shadow * sun_strength * day * sky_factor;

        // W71: Cook-Torrance GGX Microfacet Specular + Energy-Conserving Diffuse BRDF (Sun + Moon)
        let half_sun = normalize(sun_dir + view_dir);
        let ndoth_sun = max(dot(n, half_sun), 0.0);
        let hdotv_sun = max(dot(half_sun, view_dir), 0.0);
        let d_sun = distribution_ggx(ndoth_sun, pbr_roughness);
        let g_sun = geometry_smith(ndotv, ndotl, pbr_roughness);
        let f_sun = fresnel_schlick(hdotv_sun, pbr_f0);
        let spec_sun = (d_sun * g_sun * f_sun) / (4.0 * ndotv * ndotl + 0.001);
        let kd_sun = (vec3<f32>(1.0) - f_sun) * (1.0 - pbr_metallic);
        let direct_sun = (kd_sun * base + min(spec_sun, vec3<f32>(4.5))) * ndotl * sun_radiance;

        // Moonlight Cook-Torrance contribution at night
        let moon_dir = -sun_dir;
        let moon_ndotl = max(dot(n, moon_dir), 0.0);
        let moon_radiance = vec3<f32>(0.22, 0.32, 0.56) * (1.0 - day) * 0.42 * sky_factor;
        let half_moon = normalize(moon_dir + view_dir);
        let ndoth_moon = max(dot(n, half_moon), 0.0);
        let hdotv_moon = max(dot(half_moon, view_dir), 0.0);
        let f_moon = fresnel_schlick(hdotv_moon, pbr_f0);
        let spec_moon = (distribution_ggx(ndoth_moon, pbr_roughness) * geometry_smith(ndotv, moon_ndotl, pbr_roughness) * f_moon)
            / (4.0 * ndotv * moon_ndotl + 0.001);
        let kd_moon = (vec3<f32>(1.0) - f_moon) * (1.0 - pbr_metallic);
        let direct_moon = (kd_moon * base + min(spec_moon, vec3<f32>(2.5))) * moon_ndotl * moon_radiance;

        // Back-lit subsurface scattering driven by foliage flags & LabPBR SSS channel
        let is_foliage_sss = !is_water && (tint_mode == 1u || tint_mode == 2u || is_cross_plant);
        let eff_sss = max(select(0.0, 0.65, is_foliage_sss), pbr_sss);
        var sss_light = vec3<f32>(0.0);
        if (!is_water && eff_sss > 0.02) {
            let back_scatter = pow(max(dot(-view_dir, sun_dir), 0.0), 3.0);
            let sss_tint = select(base * 0.85 + vec3<f32>(0.15), vec3<f32>(0.42, 0.56, 0.24), is_foliage_sss);
            sss_light = sun_col * sss_tint * back_scatter * (0.35 + 0.65 * map_shadow) * day * sky_factor * (1.0 - rain * 0.7) * eff_sss;
        }

        let hide_sky_flashes = ((globals.render_meta.y >> 10u) & 1u) != 0u;
        let flash_light = select(vec3<f32>(0.75, 0.84, 1.0) * thunder * sky_factor, vec3<f32>(0.0), hide_sky_flashes);

        // Energy-conserving ambient + environment IBL & W76 SSR reflection (ice, wet puddles, gold/iron/obsidian)
        let f_amb = fresnel_schlick_roughness(ndotv, pbr_f0, pbr_roughness);
        let kd_amb = (vec3<f32>(1.0) - f_amb) * (1.0 - pbr_metallic);
        let refl_dir = reflect(-view_dir, n);
        let env_sky = sky_color(refl_dir, false);
        let env_cave = ambient * 0.85 + torch_light * 0.35;
        var env_refl = mix(env_cave, env_sky, sky_factor * (1.0 - pbr_roughness * 0.55));
        var solid_ssr = vec4<f32>(0.0);
        if (!is_water && (pbr_smoothness > 0.65 || rain_wetness > 0.25) && dist < 44.0) {
            let ssr_fade = 1.0 - smoothstep(32.0, 44.0, dist);
            let ssr_weight = max(smoothstep(0.65, 0.92, pbr_smoothness), rain_wetness * 0.85) * ssr_fade;
            solid_ssr = trace_ssr(input.world_pos, geom_n, refl_dir, view_dir, input.clip_pos.xy, pbr_roughness);
            env_refl = mix(env_refl, solid_ssr.rgb, solid_ssr.a * ssr_weight);
        }
        let spec_ibl_weight = (1.0 - pbr_roughness * 0.82) * mix(0.65, 1.0, pbr_metallic);
        let ambient_spec = env_refl * f_amb * spec_ibl_weight;
        let ambient_diff = base * kd_amb * (ambient + sss_light + torch_light + flash_light);

        // W06 + W71: Combined block-flag & LabPBR per-texel HDR emission into Karis Bloom
        let extra_flags_pbr = (input.mat_flags >> 8u) & 0xFFu;
        var emissive_tint = vec3<f32>(1.35, 1.24, 1.08);
        if ((extra_flags_pbr & 0x80u) != 0u) {
            emissive_tint = vec3<f32>(1.85, 0.92, 0.34);
        } else if ((extra_flags_pbr & 0x02u) != 0u) {
            emissive_tint = vec3<f32>(0.48, 1.72, 2.05);
        } else if ((extra_flags_pbr & 0x01u) != 0u) {
            emissive_tint = vec3<f32>(1.92, 1.34, 0.68);
        } else if ((extra_flags_pbr & 0x08u) != 0u) {
            emissive_tint = vec3<f32>(1.88, 0.34, 0.20);
        } else if ((extra_flags_pbr & 0x10u) != 0u) {
            emissive_tint = vec3<f32>(1.38, 0.82, 1.95);
        } else if ((extra_flags_pbr & 0x04u) != 0u) {
            emissive_tint = vec3<f32>(1.55, 1.38, 1.45);
        }
        let combined_ao = input.ao * pbr_ao;
        let flag_emissive = select(vec3<f32>(0.0), base * emissive_tint * select(1.0, max(pbr_emission, 0.35), pbr_emission > 0.01), is_emissive);
        let texel_emissive = select(base * emissive_tint * pbr_emission * 1.15, vec3<f32>(0.0), is_emissive);
        shaded = (ambient_diff + ambient_spec + direct_sun + direct_moon) * combined_ao + flag_emissive + texel_emissive;

        // Rain puddle mirror sheen on exposed top faces (blends SSR over sky reflection)
        if (!is_water && rain_wetness > 0.05) {
            let puddle_fres = pow(1.0 - ndotv, 3.0);
            let puddle_refl = mix(env_sky, solid_ssr.rgb, solid_ssr.a);
            shaded = mix(shaded, puddle_refl, rain_wetness * puddle_fres * 0.42);
        }

        if (is_water) {
            shaded = shade_pbr_water(
                input.world_pos,
                input.clip_pos,
                input.biome_tint,
                n,
                geom_n,
                view_dir,
                sun_dir,
                sun_col,
                dist,
                time,
                day,
                rain,
                shadow,
                sky_factor,
            );
            // Background is already refracted & composited physically in-shader -> opaque output avoids double-blending
            alpha = 1.0;
        }

        // Volumetric sun-shaft atmospheric scatter
        let sun_scatter = pow(max(dot(-view_dir, sun_dir), 0.0), 6.0);
        let shaft_amt = clamp(dist / 95.0, 0.0, 1.0) * sun_scatter * (0.22 + sunset * 0.35) * day * (1.0 - rain * 0.8);
        shaded += vec3<f32>(1.05, 0.76, 0.44) * shaft_amt;
    }

    // Smooth atmospheric distance fog & cave sky-exposure attenuation (1.21.11 Nether uses fixed crimson fog without sky_exp damping)
    let is_nether_dim = (globals.render_meta.y & 0xFFu) == 1u;
    let horizon_dir = normalize(vec3<f32>(-view_dir.x, max(-view_dir.y, 0.02), -view_dir.z));
    let sky_exp = select(clamp(globals.camera_pos.w, 0.0, 1.0), 1.0, is_nether_dim);
    let cave_fog_col = vec3<f32>(0.014, 0.015, 0.020);
    let fog_col = mix(cave_fog_col, sky_color(horizon_dir, false), sky_exp);
    let rain_fog = select(
        clamp(input.fog * mix(0.28, 1.0, sky_exp) + rain * sky_exp * smoothstep(12.0, 72.0, dist) * 0.56, 0.0, 1.0),
        clamp(input.fog, 0.0, 1.0),
        is_nether_dim,
    );
    shaded = mix(shaded, fog_col, rain_fog);

    if (uw > 0.001) {
        let uw_dist = max(globals.biome_water_fog_color.w, 8.0);
        let uw_fog = clamp(1.0 - exp(-dist * (2.6 / uw_dist)), 0.0, 0.96) * uw;
        let uw_col = globals.biome_water_fog_color.rgb * (0.36 + 0.64 * day + night_vision * 0.35);
        shaded = mix(shaded, uw_col, uw_fog);
    }
    if (globals.fog_cloud_params.z > 1.5) {
        // Vanilla 26.4.1 Powder Snow Fog (0.0..2.0 blocks pale ice-blue)
        let snow_fog = smoothstep(0.0, 2.0, dist);
        shaded = mix(shaded, vec3<f32>(0.34, 0.49, 0.58), snow_fog);
    } else if (globals.fog_cloud_params.z > 0.5) {
        let lava_fog = smoothstep(0.25, 2.0, dist);
        shaded = mix(shaded, vec3<f32>(0.62, 0.12, 0.015), lava_fog);
    }

    if (is_portal) {
        alpha = 0.78;
    }
    // Pure Vanilla preserves exact linear->sRGB color fidelity; Shader Packs apply ACES tone mapping
    if (pbr_mode) {
        shaded = filmic_tonemap(shaded * globals.shader_params.w);
    }
    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
