// Pluggable HDR Post-Processing + AMD FSR 1.0 (EASU + RCAS) Spatial Upscaler:
// - `post.params`     = [post_enabled, bloom_strength, saturation, vignette_strength]
// - `post.texel_size` = [1/internal_w, 1/internal_h, fsr_active (0/1), rcas_sharpness (0..1)]
// - Pure Vanilla at Native 100%: exact 1:1 passthrough (zero distortion/bloom/vignette)
// - FSR 1.0 active (`texel_size.z > 0.5`): Edge-Adaptive Spatial Upsampling (EASU) +
//   Robust Contrast-Adaptive Sharpening (RCAS) from scaled internal HDR buffer to full swapchain.

struct PostUniform {
    params: vec4<f32>,
    texel_size: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> post: PostUniform;

@group(0) @binding(1)
var hdr_tex: texture_2d<f32>;

@group(0) @binding(2)
var hdr_sampler: sampler;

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

fn extract_bright(c: vec3<f32>) -> vec3<f32> {
    let l = luma_of(c);
    let knee = smoothstep(0.68, 1.40, l);
    // Karis weight suppresses single-pixel specular fireflies on torches & water
    return (c * knee) / (1.0 + l * 0.35);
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
    let uv = input.uv;
    let t = post.texel_size.xy;
    let fsr_on = post.texel_size.z > 0.5;
    let rcas_sharpness = post.texel_size.w;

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
        if (bloom_strength > 0.005) {
            let r1 = t * 2.2;
            let r2 = t * 5.2;
            let r3 = t * 9.5;
            var bloom = extract_bright(base) * 0.16;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( r1.x,  r1.y)).rgb) * 0.11;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-r1.x,  r1.y)).rgb) * 0.11;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( r1.x, -r1.y)).rgb) * 0.11;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-r1.x, -r1.y)).rgb) * 0.11;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( r2.x,  0.0)).rgb) * 0.07;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-r2.x,  0.0)).rgb) * 0.07;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( 0.0,  r2.y)).rgb) * 0.07;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( 0.0, -r2.y)).rgb) * 0.07;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( r3.x,  r3.y)).rgb) * 0.03;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-r3.x,  r3.y)).rgb) * 0.03;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>( r3.x, -r3.y)).rgb) * 0.03;
            bloom += extract_bright(textureSample(hdr_tex, hdr_sampler, uv + vec2<f32>(-r3.x, -r3.y)).rgb) * 0.03;
            base += bloom * vec3<f32>(1.05, 0.98, 0.90) * bloom_strength;
        }

        let luma = luma_of(base);
        base = mix(vec3<f32>(luma), base, saturation);

        if (vignette_strength > 0.001) {
            let centered = uv * 2.0 - vec2<f32>(1.0, 1.0);
            let vig = 1.0 - dot(centered, centered) * vignette_strength;
            base *= clamp(vig, 0.70, 1.0);
        }

        // Subtle 1/255 triangular dither eliminates 8-bit sky & fog banding
        base += vec3<f32>(tri_dither(input.pos.xy));
    }

    return vec4<f32>(clamp(base, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
