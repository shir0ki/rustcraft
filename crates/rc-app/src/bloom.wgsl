// W77 + W78: 5-Level Jimenez 13-Tap Downsample / 9-Tap Tent Upsample HDR Bloom Pyramid
// + 1x1 GPU Asymmetric Auto-Exposure Adaptation (reading full-scene avg luma from 1/32 Bloom mip alpha).

struct BloomUniform {
    // x = 1/src_w, y = 1/src_h, z = is_first_level (bloom_down) or frame_dt (exposure), w = tent_radius (bloom_up) or exp_valid (exposure)
    params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> bloom_u: BloomUniform;

@group(0) @binding(1)
var src_tex: texture_2d<f32>;

@group(0) @binding(2)
var src_sampler: sampler;

@group(0) @binding(3)
var prev_exp_tex: texture_2d<f32>;

struct BloomOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn bloom_vs(@builtin(vertex_index) vid: u32) -> BloomOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: BloomOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn luma_of(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn karis_weight(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + max(luma_of(c), 0.0));
}

fn prefilter_bright(c: vec3<f32>) -> vec3<f32> {
    let l = max(luma_of(c), 0.0);
    let knee = smoothstep(0.64, 1.32, l);
    return (c * knee) / (1.0 + l * 0.28);
}

fn sample_down_tap(uv: vec2<f32>, is_first: bool) -> vec4<f32> {
    let c = textureSampleLevel(src_tex, src_sampler, clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0);
    if (is_first) {
        let raw_luma = clamp(luma_of(c.rgb), 0.0, 4.0);
        return vec4<f32>(prefilter_bright(c.rgb), raw_luma);
    }
    return c;
}

/// Jimenez (COD:AW) 13-tap anti-flicker downsample with Level-0 Karis firefly suppression.
/// Propagates thresholded bloom in `.rgb` and unthresholded scene average luminance in `.a`.
@fragment
fn bloom_down_fs(input: BloomOut) -> @location(0) vec4<f32> {
    let t = bloom_u.params.xy;
    let uv = input.uv;
    let is_first = bloom_u.params.z > 0.5;

    let a = sample_down_tap(uv + vec2<f32>(-2.0 * t.x,  2.0 * t.y), is_first);
    let b = sample_down_tap(uv + vec2<f32>( 0.0,        2.0 * t.y), is_first);
    let c = sample_down_tap(uv + vec2<f32>( 2.0 * t.x,  2.0 * t.y), is_first);

    let d = sample_down_tap(uv + vec2<f32>(-2.0 * t.x,  0.0), is_first);
    let e = sample_down_tap(uv, is_first);
    let f = sample_down_tap(uv + vec2<f32>( 2.0 * t.x,  0.0), is_first);

    let g = sample_down_tap(uv + vec2<f32>(-2.0 * t.x, -2.0 * t.y), is_first);
    let h = sample_down_tap(uv + vec2<f32>( 0.0,       -2.0 * t.y), is_first);
    let i = sample_down_tap(uv + vec2<f32>( 2.0 * t.x, -2.0 * t.y), is_first);

    let j = sample_down_tap(uv + vec2<f32>(-t.x,  t.y), is_first);
    let k = sample_down_tap(uv + vec2<f32>( t.x,  t.y), is_first);
    let l = sample_down_tap(uv + vec2<f32>(-t.x, -t.y), is_first);
    let m = sample_down_tap(uv + vec2<f32>( t.x, -t.y), is_first);

    // Average luminance channel propagates cleanly with standard Jimenez weights
    let avg_luma = e.a * 0.125
        + (a.a + c.a + g.a + i.a) * 0.03125
        + (b.a + d.a + f.a + h.a) * 0.0625
        + (j.a + k.a + l.a + m.a) * 0.125;

    if (is_first) {
        // Karis average over the 5 overlapping 2x2 boxes eliminates single-pixel specular fireflies
        let g0 = (a.rgb + b.rgb + d.rgb + e.rgb) * 0.25;
        let g1 = (b.rgb + c.rgb + e.rgb + f.rgb) * 0.25;
        let g2 = (d.rgb + e.rgb + g.rgb + h.rgb) * 0.25;
        let g3 = (e.rgb + f.rgb + h.rgb + i.rgb) * 0.25;
        let g4 = (j.rgb + k.rgb + l.rgb + m.rgb) * 0.25;

        let w0 = karis_weight(g0) * 0.125;
        let w1 = karis_weight(g1) * 0.125;
        let w2 = karis_weight(g2) * 0.125;
        let w3 = karis_weight(g3) * 0.125;
        let w4 = karis_weight(g4) * 0.500;
        let rgb = (g0 * w0 + g1 * w1 + g2 * w2 + g3 * w3 + g4 * w4) / max(w0 + w1 + w2 + w3 + w4, 1e-4);
        return vec4<f32>(max(rgb, vec3<f32>(0.0)), avg_luma);
    }

    let rgb = e.rgb * 0.125
        + (a.rgb + c.rgb + g.rgb + i.rgb) * 0.03125
        + (b.rgb + d.rgb + f.rgb + h.rgb) * 0.0625
        + (j.rgb + k.rgb + l.rgb + m.rgb) * 0.125;
    return vec4<f32>(max(rgb, vec3<f32>(0.0)), avg_luma);
}

/// 9-tap Tent Filter upsample (additively blended onto the next higher-resolution mip).
@fragment
fn bloom_up_fs(input: BloomOut) -> @location(0) vec4<f32> {
    let t = bloom_u.params.xy * max(bloom_u.params.w, 1.0);
    let uv = input.uv;

    let a = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>(-t.x,  t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let b = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>( 0.0,  t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let c = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>( t.x,  t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;

    let d = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>(-t.x,  0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let e = textureSampleLevel(src_tex, src_sampler, clamp(uv,                        vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let f = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>( t.x,  0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;

    let g = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>(-t.x, -t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let h = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>( 0.0, -t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    let i = textureSampleLevel(src_tex, src_sampler, clamp(uv + vec2<f32>( t.x, -t.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;

    let tent = (e * 4.0 + (b + d + f + h) * 2.0 + (a + c + g + i)) * (1.0 / 16.0);
    // Gentle energy weight per octave keeps the 5-level pyramid lush without blowing out bright skies
    return vec4<f32>(tent * 0.42, 0.0);
}

/// W78: 1x1 Human-Eye Auto-Exposure Adaptation reading scene average luminance from 1/32 Bloom mip (`src_tex.a`).
/// Asymmetric speed: dark -> bright fast (2.5/s), bright -> dark slow (0.9/s), safely clamped to `[0.75, 1.45]`.
@fragment
fn exposure_adapt_fs(_input: BloomOut) -> @location(0) vec4<f32> {
    var luma_sum = 0.0;
    var w_sum = 0.0;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let uv = (vec2<f32>(f32(x), f32(y)) + vec2<f32>(0.5)) * 0.25;
            // Center-weighted metering emphasizes what the player is looking at (cave mouth vs sky)
            let d = length(uv - vec2<f32>(0.5));
            let w = mix(1.4, 0.65, clamp(d * 1.4, 0.0, 1.0));
            let l = textureSampleLevel(src_tex, src_sampler, uv, 0.0).a;
            luma_sum += l * w;
            w_sum += w;
        }
    }
    let avg_luma = max(luma_sum / max(w_sum, 1e-4), 0.03);
    let target_exp = clamp(0.28 / max(avg_luma, 0.06), 0.75, 1.45);

    let dt = clamp(bloom_u.params.z, 0.001, 0.25);
    let valid = bloom_u.params.w > 0.5;
    if (!valid) {
        return vec4<f32>(target_exp, avg_luma, 0.0, 1.0);
    }

    let prev_exp = clamp(textureLoad(prev_exp_tex, vec2<i32>(0, 0), 0).r, 0.75, 1.45);
    let adapt_rate = select(0.9, 2.5, target_exp < prev_exp);
    let blend = 1.0 - exp(-dt * adapt_rate);
    let adapted = clamp(mix(prev_exp, target_exp, blend), 0.75, 1.45);
    return vec4<f32>(adapted, avg_luma, 0.0, 1.0);
}
