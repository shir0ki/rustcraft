// Pluggable HDR Post-Processing + AMD FSR 1.0 (EASU + RCAS) Spatial Upscaler:
// - `post.params`        = [post_enabled, bloom_strength, saturation, vignette_strength]
// - `post.texel_size`    = [1/internal_w, 1/internal_h, fsr_active (0/1), rcas_sharpness (0..1)]
// - `post.effect_params` = [portal_warp, nausea_warp, elapsed_secs, darkness_factor]
// - `post.portal_fade`   = [portal_raw, distortion_scale, blindness_strength, aspect_ratio]
// - Pure Vanilla at Native 100%: exact 1:1 passthrough when no status/portal effects are active.
// - FSR 1.0 active (`texel_size.z > 0.5`): Edge-Adaptive Spatial Upsampling (EASU) +
//   Robust Contrast-Adaptive Sharpening (RCAS) from scaled internal HDR buffer to full swapchain.

// W79: Preprocessable ShaderPackMeta option constants
const OPT_GTAO_ENABLED: bool = true;
const OPT_GODRAYS_ENABLED: bool = true;

struct PostUniform {
    params: vec4<f32>,
    texel_size: vec4<f32>,
    effect_params: vec4<f32>,
    portal_fade: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> post: PostUniform;

@group(0) @binding(1)
var hdr_tex: texture_2d<f32>;

@group(0) @binding(2)
var hdr_sampler: sampler;

@group(0) @binding(3)
var gtao_tex: texture_2d<f32>;

@group(0) @binding(4)
var bloom_tex: texture_2d<f32>;

@group(0) @binding(5)
var godray_tex: texture_2d<f32>;

@group(0) @binding(6)
var exposure_tex: texture_2d<f32>;

struct PostOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn post_vs(@builtin(vertex_index) vid: u32) -> PostOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: PostOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn luma_of(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn tri_dither(px: vec2<f32>) -> f32 {
    let n = fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
    return (n * 2.0 - 1.0) * (0.5 / 255.0);
}

/// AMD FSR 1.0 inspired Edge-Adaptive Spatial Upsampling (EASU) +
/// Robust Contrast-Adaptive Sharpening (RCAS) in a single high-speed WGSL pass.
fn sample_fsr_easu_rcas(uv: vec2<f32>, texel: vec2<f32>, sharpness: f32) -> vec3<f32> {
    // 5-tap cross neighborhood in internal render-target space
    let c = textureSample(hdr_tex, hdr_sampler, uv).rgb;
    let n = textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(0.0, -texel.y)).rgb;
    let s = textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(0.0,  texel.y)).rgb;
    let w = textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-texel.x, 0.0)).rgb;
    let e = textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( texel.x, 0.0)).rgb;

    // Directional gradient analysis (EASU edge alignment)
    let ln = luma_of(n);
    let ls = luma_of(s);
    let lw = luma_of(w);
    let le = luma_of(e);
    let grad_x = abs(le - lw);
    let grad_y = abs(ls - ln);
    let edge_bias = clamp((grad_x - grad_y) / (grad_x + grad_y + 0.001), -1.0, 1.0);

    // Directional Lanczos-like pre-filter along the detected edge
    let h_avg = (w + e) * 0.5;
    let v_avg = (n + s) * 0.5;
    let edge_blend = mix(v_avg, h_avg, 0.5 - edge_bias * 0.5);
    let easu = mix(c, edge_blend, 0.14);

    // RCAS: contrast-adaptive anti-ringing sharpening
    let mn = min(min(min(n, s), min(w, e)), easu);
    let mx = max(max(max(n, s), max(w, e)), easu);
    let contrast = clamp(min(mn, vec3<f32>(1.0) - mx) / max(mx, vec3<f32>(0.001)), vec3<f32>(0.0), vec3<f32>(1.0));
    let w_rcas = sqrt(contrast) * (-0.22 * sharpness);
    let sharpened = (easu + (n + s + w + e) * w_rcas) / (vec3<f32>(1.0) + 4.0 * w_rcas);

    // Clamp to local neighborhood bounds to guarantee zero halo/ringing on voxel edges
    return clamp(sharpened, mn * 0.96, mx * 1.04);
}

@fragment
fn post_fs(input: PostOut) -> @location(0) vec4<f32> {
    let raw_uv = input.uv;
    let t = post.texel_size.xy;
    let fsr_on = post.texel_size.z > 0.5;
    let rcas_sharpness = post.texel_size.w;

    // W58: Status & portal distortion parameters
    let portal_warp = post.effect_params.x;
    let nausea_warp = post.effect_params.y;
    let t_sec = post.effect_params.z;
    let darkness_factor = post.effect_params.w;
    let portal_raw = post.portal_fade.x;
    let blindness = post.portal_fade.z;
    let aspect = max(post.portal_fade.w, 0.5);

    var uv = raw_uv;

    // 1. Nether Portal gentle swirl refraction (disabled cleanly when Distortion Effect Scale == 0)
    if (portal_warp > 0.001) {
        var c = uv - vec2<f32>(0.5, 0.5);
        let r = length(c);
        let swirl = portal_warp * (1.15 * (1.0 - smoothstep(0.0, 0.92, r)) + 0.18 * sin(t_sec * 3.1 + r * 6.5));
        let cs = cos(swirl);
        let sn = sin(swirl);
        c = vec2<f32>(c.x * cs - c.y * sn, c.x * sn + c.y * cs);
        let breathe = 1.0 - portal_warp * (0.065 + 0.025 * sin(t_sec * 2.6));
        uv = clamp(c * breathe + vec2<f32>(0.5, 0.5), vec2<f32>(0.001), vec2<f32>(0.999));
    }

    // 2. Nausea classic low-frequency sine S-curve breathing distortion
    if (nausea_warp > 0.001) {
        let wave_x = sin(uv.y * 5.2 + t_sec * 2.15) * 0.022 * nausea_warp;
        let wave_y = sin(uv.x * 4.4 - t_sec * 1.75) * 0.018 * nausea_warp;
        let s_scale = 1.0 - nausea_warp * (0.045 + 0.03 * sin(t_sec * 1.55));
        let nc = (uv - vec2<f32>(0.5, 0.5)) * s_scale + vec2<f32>(wave_x, wave_y);
        uv = clamp(nc + vec2<f32>(0.5, 0.5), vec2<f32>(0.001), vec2<f32>(0.999));
    }

    var base = select(
        textureSample(hdr_tex, hdr_sampler, uv).rgb,
        sample_fsr_easu_rcas(uv, t, rcas_sharpness),
        fsr_on,
    );

    let post_on = post.params.x > 0.5;
    let bloom_strength = post.params.y;
    let saturation = post.params.z;
    let vignette_strength = post.params.w;

    if (post_on) {
        // W74/W79: Composite depth-aware blurred half-res GTAO into shaded surfaces while protecting sky & emissive lights
        if (OPT_GTAO_ENABLED) {
            let gtao_sample = textureSample(gtao_tex, hdr_sampler, uv);
            let gtao_ao = clamp(gtao_sample.r, 0.16, 1.0);
            let gtao_geom_mask = clamp(gtao_sample.g, 0.0, 1.0);
            let emissive_protect = smoothstep(0.75, 1.35, luma_of(base));
            let gtao_weight = 0.72 * gtao_geom_mask * (1.0 - emissive_protect);
            base *= mix(1.0, gtao_ao, gtao_weight);
        }

        // W78: Human-eye asymmetric auto-exposure (`[0.75, 1.45]`) driven by 1/32 Bloom mip average luminance
        let auto_exp = clamp(textureLoad(exposure_tex, vec2<i32>(0, 0), 0).r, 0.75, 1.45);
        base *= auto_exp;

        // W77: 5-Level Jimenez/Tent HDR Bloom Pyramid
        if (bloom_strength > 0.005) {
            let bloom_pyr = textureSample(bloom_tex, hdr_sampler, uv).rgb;
            base += bloom_pyr * vec3<f32>(1.05, 0.98, 0.90) * bloom_strength;
        }

        // W77/W79: Half-res Shadow-Map Raymarched Volumetric Crepuscular God-Rays
        if (OPT_GODRAYS_ENABLED) {
            let godrays = textureSample(godray_tex, hdr_sampler, uv).rgb;
            base += godrays;
        }

        let luma = luma_of(base);
        base = mix(vec3<f32>(luma), base, saturation);

        if (vignette_strength > 0.001) {
            let centered = raw_uv * 2.0 - vec2<f32>(1.0, 1.0);
            let vig = 1.0 - dot(centered, centered) * vignette_strength;
            base *= clamp(vig, 0.70, 1.0);
        }

        // Subtle 1/255 triangular dither eliminates 8-bit sky & fog banding
        base += vec3<f32>(tri_dither(input.pos.xy));
    }

    // 3. Nether Portal purple fade (always runs even when Distortion Effect Scale == 0 for motion-sickness safety)
    if (portal_raw > 0.001) {
        let pc = raw_uv - vec2<f32>(0.5, 0.5);
        let pr = length(pc);
        let band = 0.5 + 0.5 * sin(atan2(pc.y, pc.x) * 4.0 + pr * 10.0 - t_sec * 3.8);
        let portal_col = mix(vec3<f32>(0.36, 0.05, 0.68), vec3<f32>(0.72, 0.24, 0.96), band);
        let fade_amt = clamp(portal_raw * (0.42 + 0.16 * smoothstep(0.1, 0.85, pr)), 0.0, 0.62);
        base = mix(base, portal_col, fade_amt);
    }

    // 4. Blindness (~5 block pure black sphere curtain)
    if (blindness > 0.001) {
        let ac = (raw_uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(aspect, 1.0);
        let d = length(ac);
        let sphere_mask = smoothstep(0.18, 0.62, d);
        let blind_amt = clamp(blindness * (0.58 + 0.42 * sphere_mask), 0.0, 0.985);
        base = mix(base, vec3<f32>(0.008, 0.008, 0.012), blind_amt);
    }

    // 5. Deep Dark Darkness (slow cosine breathing visibility between ~15 and ~6 blocks)
    if (darkness_factor > 0.001) {
        let ac = (raw_uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(aspect, 1.0);
        let d = length(ac);
        // `darkness_factor` oscillates 0..1; map to inner/outer sphere radii representing 15..6 block fog
        let inner_r = mix(0.42, 0.16, darkness_factor);
        let outer_r = mix(0.95, 0.52, darkness_factor);
        let dark_sphere = smoothstep(inner_r, outer_r, d);
        let dark_amt = clamp(darkness_factor * (0.34 + 0.64 * dark_sphere), 0.0, 0.96);
        base = mix(base, vec3<f32>(0.006, 0.012, 0.018), dark_amt);
    }

    return vec4<f32>(clamp(base, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
