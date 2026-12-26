// W74: Half-Resolution Ground-Truth Ambient Occlusion (GTAO) + Depth-Aware Bilateral Blur
// - Runs only when a shader pack is active; zero cost in Pure Vanilla mode.
// - Reconstructs world-space position & normal from `curr_depth_tex`.
// - Uses TAA frame-indexed Interleaved Gradient Noise (IGN) rotation with 2 directions x 3 steps.

struct GtaoUniform {
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,    // xyz = camera world pos, w = frame_index (0..63)
    params: vec4<f32>,        // x = full_w, y = full_h, z = half_w, w = half_h
};

@group(0) @binding(0)
var<uniform> gtao_u: GtaoUniform;

@group(0) @binding(1)
var depth_tex: texture_depth_2d;

// Used by blur pass (`gtao_blur_fs`)
@group(0) @binding(2)
var gtao_raw_tex: texture_2d<f32>;

struct GtaoOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn gtao_vs(@builtin(vertex_index) vid: u32) -> GtaoOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: GtaoOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn load_depth_clamped(px: vec2<i32>, dims: vec2<i32>) -> f32 {
    let c = clamp(px, vec2<i32>(0), dims - vec2<i32>(1));
    return textureLoad(depth_tex, c, 0);
}

fn reconstruct_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world_h = gtao_u.inv_view_proj * ndc;
    return world_h.xyz / max(abs(world_h.w), 1e-5) * sign(world_h.w);
}

fn ign_temporal(px: vec2<f32>, frame_idx: f32) -> f32 {
    let jitter_px = px + vec2<f32>(frame_idx * 5.588238, frame_idx * 3.172911);
    return fract(52.9829189 * fract(dot(jitter_px, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn gtao_fs(input: GtaoOut) -> @location(0) vec4<f32> {
    let full_dims = vec2<i32>(max(i32(gtao_u.params.x), 1), max(i32(gtao_u.params.y), 1));
    let full_dims_f = vec2<f32>(full_dims);
    let full_px = clamp(vec2<i32>(floor(input.uv * full_dims_f)), vec2<i32>(0), full_dims - vec2<i32>(1));

    let d0 = load_depth_clamped(full_px, full_dims);
    // Sky background: never occlude
    if (d0 >= 0.99985) {
        return vec4<f32>(1.0, 0.0, 1.0, 1.0);
    }

    let uv0 = (vec2<f32>(full_px) + vec2<f32>(0.5)) / full_dims_f;
    let p0 = reconstruct_world_pos(uv0, d0);
    let view_vec = gtao_u.camera_pos.xyz - p0;
    let cam_dist = length(view_vec);
    let view_dir = view_vec / max(cam_dist, 1e-4);

    // Reconstruct geometric normal using closest-depth 4-neighbor derivatives (avoids silhouette halos)
    let dl = load_depth_clamped(full_px + vec2<i32>(-1, 0), full_dims);
    let dr = load_depth_clamped(full_px + vec2<i32>( 1, 0), full_dims);
    let du = load_depth_clamped(full_px + vec2<i32>( 0,-1), full_dims);
    let dd = load_depth_clamped(full_px + vec2<i32>( 0, 1), full_dims);

    let px_h = select(full_px + vec2<i32>(1, 0), full_px + vec2<i32>(-1, 0), abs(dl - d0) < abs(dr - d0));
    let dh = select(dr, dl, abs(dl - d0) < abs(dr - d0));
    let ph = reconstruct_world_pos((vec2<f32>(px_h) + vec2<f32>(0.5)) / full_dims_f, dh);
    let dpdx_ws = select(ph - p0, p0 - ph, abs(dl - d0) < abs(dr - d0));

    let px_v = select(full_px + vec2<i32>(0, 1), full_px + vec2<i32>(0, -1), abs(du - d0) < abs(dd - d0));
    let dv = select(dd, du, abs(du - d0) < abs(dd - d0));
    let pv = reconstruct_world_pos((vec2<f32>(px_v) + vec2<f32>(0.5)) / full_dims_f, dv);
    let dpdy_ws = select(pv - p0, p0 - pv, abs(du - d0) < abs(dd - d0));

    let raw_n = cross(dpdy_ws, dpdx_ws);
    let n_len = length(raw_n);
    var n_ws = select(view_dir, raw_n / max(n_len, 1e-5), n_len > 1e-6);
    if (dot(n_ws, view_dir) < 0.0) {
        n_ws = -n_ws;
    }

    // Distance fade so distant fogged hills don't waste AO contrast
    let dist_fade = 1.0 - smoothstep(42.0, 96.0, cam_dist);
    if (dist_fade <= 0.01) {
        return vec4<f32>(1.0, 1.0, clamp(cam_dist / 128.0, 0.0, 1.0), 1.0);
    }

    let world_radius = 1.65;
    let screen_radius = clamp((world_radius / max(cam_dist, 0.45)) * full_dims_f.y * 0.48, 3.5, 28.0);
    let noise = ign_temporal(input.pos.xy, gtao_u.camera_pos.w);
    let jitter = fract(noise * 3.719);
    let base_angle = noise * 3.14159265;

    var ao_acc = 0.0;
    // 2 orthogonal directions x 3 steps per side (2 x 2 x 3 = 12 depth taps)
    for (var dir_i = 0; dir_i < 2; dir_i++) {
        let ang = base_angle + f32(dir_i) * 1.5707963;
        let dir_px = vec2<f32>(cos(ang), sin(ang));

        var max_h_pos = 0.0;
        var max_h_neg = 0.0;

        for (var step_i = 1; step_i <= 3; step_i++) {
            let frac = (f32(step_i) - 0.35 + jitter * 0.35) / 3.0;
            let off_px = dir_px * (screen_radius * frac);

            // Positive side
            let sp_pos = vec2<i32>(round(vec2<f32>(full_px) + off_px));
            let d_pos = load_depth_clamped(sp_pos, full_dims);
            if (d_pos < 0.99985) {
                let p_pos = reconstruct_world_pos((vec2<f32>(sp_pos) + vec2<f32>(0.5)) / full_dims_f, d_pos);
                let v_pos = p_pos - p0;
                let dist_pos = length(v_pos);
                if (dist_pos > 0.02 && dist_pos < world_radius * 1.45) {
                    let sin_h = dot(v_pos / dist_pos, n_ws) - 0.06;
                    let falloff = clamp(1.0 - (dist_pos / (world_radius * 1.45)), 0.0, 1.0);
                    max_h_pos = max(max_h_pos, clamp(sin_h, 0.0, 1.0) * falloff * falloff);
                }
            }

            // Negative side
            let sp_neg = vec2<i32>(round(vec2<f32>(full_px) - off_px));
            let d_neg = load_depth_clamped(sp_neg, full_dims);
            if (d_neg < 0.99985) {
                let p_neg = reconstruct_world_pos((vec2<f32>(sp_neg) + vec2<f32>(0.5)) / full_dims_f, d_neg);
                let v_neg = p_neg - p0;
                let dist_neg = length(v_neg);
                if (dist_neg > 0.02 && dist_neg < world_radius * 1.45) {
                    let sin_h = dot(v_neg / dist_neg, n_ws) - 0.06;
                    let falloff = clamp(1.0 - (dist_neg / (world_radius * 1.45)), 0.0, 1.0);
                    max_h_neg = max(max_h_neg, clamp(sin_h, 0.0, 1.0) * falloff * falloff);
                }
            }
        }

        let vis = 1.0 - 0.5 * (max_h_pos + max_h_neg);
        ao_acc += clamp(vis, 0.0, 1.0);
    }

    let raw_ao = pow(clamp(ao_acc * 0.5, 0.0, 1.0), 1.35);
    let final_ao = mix(1.0, clamp(raw_ao, 0.16, 1.0), dist_fade);
    return vec4<f32>(final_ao, 1.0, clamp(cam_dist / 128.0, 0.0, 1.0), 1.0);
}

/// Depth-Aware 3x3 Bilateral Blur at half resolution to smooth IGN noise while keeping crisp voxel edges.
@fragment
fn gtao_blur_fs(input: GtaoOut) -> @location(0) vec4<f32> {
    let half_dims = vec2<i32>(max(i32(gtao_u.params.z), 1), max(i32(gtao_u.params.w), 1));
    let c_px = clamp(vec2<i32>(floor(input.uv * vec2<f32>(half_dims))), vec2<i32>(0), half_dims - vec2<i32>(1));
    let center = textureLoad(gtao_raw_tex, c_px, 0);
    if (center.g < 0.5) {
        return vec4<f32>(1.0, 0.0, 1.0, 1.0);
    }

    var sum = center.r * 4.0;
    var w_sum = 4.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            if (dx == 0 && dy == 0) {
                continue;
            }
            let sp = clamp(c_px + vec2<i32>(dx, dy), vec2<i32>(0), half_dims - vec2<i32>(1));
            let s = textureLoad(gtao_raw_tex, sp, 0);
            let spatial_w = select(1.0, 2.0, dx == 0 || dy == 0);
            let depth_diff = abs(s.b - center.b);
            let depth_w = exp(-depth_diff * 85.0);
            let w = spatial_w * depth_w * s.g;
            sum += s.r * w;
            w_sum += w;
        }
    }
    let blurred_ao = clamp(sum / max(w_sum, 1e-4), 0.16, 1.0);
    return vec4<f32>(blurred_ao, 1.0, center.b, 1.0);
}
