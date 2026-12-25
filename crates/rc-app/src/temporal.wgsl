// RustCraft Temporal Anti-Aliasing (TAA) & Temporal Super-Resolution (TSR) Resolve Pass:
// - Reconstructs world position from current frame depth + unjittered `inv_view_proj`
// - Reprojects into previous frame UV via `prev_view_proj`
// - Clamps history using 3x3 YCoCg variance clipping (Salvi / Karis anti-ghosting)
// - Accumulates into native-resolution Rgba16Float history buffer for razor-sharp TSR

struct TemporalUniform {
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    // x = 1/internal_w, y = 1/internal_h, z = base_alpha (0.10..0.20), w = history_valid (0 or 1)
    params: vec4<f32>,
    // x = jitter_ndc_x, y = jitter_ndc_y, z = internal_w, w = internal_h
    jitter_dims: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> taa: TemporalUniform;

@group(0) @binding(1)
var curr_hdr_tex: texture_2d<f32>;

@group(0) @binding(2)
var history_hdr_tex: texture_2d<f32>;

@group(0) @binding(3)
var curr_depth_tex: texture_depth_2d;

@group(0) @binding(4)
var linear_sampler: sampler;

// W78: Dynamic entity/particle mask (R8Unorm) & first-person hand depth for zero-ghosting TAA/TSR
@group(0) @binding(5)
var dynamic_mask_tex: texture_2d<f32>;

@group(0) @binding(6)
var hand_depth_tex: texture_depth_2d;

struct TaaOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn taa_vs(@builtin(vertex_index) vid: u32) -> TaaOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: TaaOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn rgb_to_ycocg(c: vec3<f32>) -> vec3<f32> {
    let y  =  0.25 * c.r + 0.5 * c.g + 0.25 * c.b;
    let co =  0.50 * c.r             - 0.50 * c.b;
    let cg = -0.25 * c.r + 0.5 * c.g - 0.25 * c.b;
    return vec3<f32>(y, co, cg);
}

fn ycocg_to_rgb(c: vec3<f32>) -> vec3<f32> {
    let tmp = c.x - c.z;
    return vec3<f32>(tmp + c.y, c.x + c.z, tmp - c.y);
}

/// Soft Karis tone-weight to prevent bright specular fireflies from dominating temporal history.
fn tonemap_weight(c: vec3<f32>) -> f32 {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return 1.0 / (1.0 + max(luma, 0.0));
}

@fragment
fn taa_fs(input: TaaOut) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let texel = taa.params.xy;
    let base_alpha = taa.params.z;
    let history_valid = taa.params.w > 0.5;

    // Sample current frame color at unjittered UV
    let unjitter_uv = uv - vec2<f32>(taa.jitter_dims.x * 0.5, -taa.jitter_dims.y * 0.5);
    let curr_rgb = textureSample(curr_hdr_tex, linear_sampler, clamp(unjitter_uv, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;

    if (!history_valid) {
        return vec4<f32>(curr_rgb, 1.0);
    }

    // Load closest depth in 3x3 neighborhood (dilated depth reduces edge ghosting on foreground silhouettes)
    let dims = vec2<i32>(i32(taa.jitter_dims.z), i32(taa.jitter_dims.w));
    let base_px = clamp(vec2<i32>(uv * taa.jitter_dims.zw), vec2<i32>(0), dims - vec2<i32>(1));
    var min_depth = 1.0;
    var max_dyn_mask = 0.0;
    var min_hand_depth = 1.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let px = clamp(base_px + vec2<i32>(dx, dy), vec2<i32>(0), dims - vec2<i32>(1));
            let d = textureLoad(curr_depth_tex, px, 0);
            if (d < min_depth) {
                min_depth = d;
            }
            let dm = textureLoad(dynamic_mask_tex, px, 0).r;
            if (dm > max_dyn_mask) {
                max_dyn_mask = dm;
            }
            let hd = textureLoad(hand_depth_tex, px, 0);
            if (hd < min_hand_depth) {
                min_hand_depth = hd;
            }
        }
    }
    let is_hand = min_hand_depth < 0.999;
    let is_dynamic = max_dyn_mask > 0.25;

    // Reconstruct world position from NDC + depth, then reproject into previous frame
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, min_depth, 1.0);
    let world_h = taa.inv_view_proj * ndc;
    let world_pos = world_h.xyz / max(abs(world_h.w), 0.00001) * sign(world_h.w);
    let prev_clip = taa.prev_view_proj * vec4<f32>(world_pos, 1.0);
    let prev_ndc = prev_clip.xy / max(abs(prev_clip.w), 0.00001);
    let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);

    // Reject off-screen history (disocclusion at screen edges)
    if (prev_uv.x < 0.0 || prev_uv.x > 1.0 || prev_uv.y < 0.0 || prev_uv.y > 1.0 || prev_clip.w <= 0.0) {
        return vec4<f32>(curr_rgb, 1.0);
    }

    // 3x3 YCoCg neighborhood moments for variance clipping (Salvi 2016)
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let s_uv = clamp(uv + vec2<f32>(f32(dx), f32(dy)) * texel, vec2<f32>(0.0), vec2<f32>(1.0));
            let s_ycocg = rgb_to_ycocg(textureSample(curr_hdr_tex, linear_sampler, s_uv).rgb);
            m1 += s_ycocg;
            m2 += s_ycocg * s_ycocg;
        }
    }
    let mean = m1 / 9.0;
    let sigma = sqrt(max(m2 / 9.0 - mean * mean, vec3<f32>(0.0)));
    // W78: Tighten YCoCg variance clipping box (`gamma = 0.75`) on moving mobs, particles & swinging hands
    let gamma = select(1.15, 0.75, is_dynamic || is_hand);
    let box_min = mean - sigma * gamma;
    let box_max = mean + sigma * gamma;

    // Sample history (first-person hand uses screen-locked UV since it moves with camera) & clamp to variance box
    let hist_uv = select(prev_uv, uv, is_hand);
    let hist_raw = textureSample(history_hdr_tex, linear_sampler, hist_uv).rgb;
    let hist_ycocg = clamp(rgb_to_ycocg(hist_raw), box_min, box_max);
    let hist_clamped = max(ycocg_to_rgb(hist_ycocg), vec3<f32>(0.0));

    // Motion-adaptive blend factor: static terrain stays silky smooth; dynamic mobs/particles/sword-swing zero ghosting
    let motion = length(prev_uv - uv);
    var alpha = clamp(base_alpha + motion * 1.8, base_alpha, 0.35);
    if (is_hand) {
        alpha = max(alpha, 0.76);
    } else if (is_dynamic) {
        alpha = max(alpha, 0.60);
    }

    // Tone-weighted blend for HDR stability
    let w_curr = alpha * tonemap_weight(curr_rgb);
    let w_hist = (1.0 - alpha) * tonemap_weight(hist_clamped);
    let resolved = (curr_rgb * w_curr + hist_clamped * w_hist) / max(w_curr + w_hist, 0.0001);

    return vec4<f32>(max(resolved, vec3<f32>(0.0)), 1.0);
}
