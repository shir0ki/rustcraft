// W77: Half-Resolution Shadow-Map Raymarched Volumetric Crepuscular God-Rays
// - 16 raymarch steps along camera view ray with IGN blue-noise jitter + temporal ping-pong accumulation
// - Queries Near (0..36m) & Far (36..200m) 2-Cascade Shadow Maps for real leaf-gap & cathedral window shafts
// - Modulated by Henyey-Greenstein Mie forward-scattering phase function

struct VolumetricUniform {
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    camera_pos: vec4<f32>,   // xyz = camera world pos, w = frame_index (0..63)
    sun_dir_rain: vec4<f32>, // xyz = normalized sun dir, w = rain_strength
    params: vec4<f32>,       // x = day (0..1), y = sunset (0..1), z = dim_id, w = history_valid (0/1)
};

@group(0) @binding(0)
var<uniform> vol_u: VolumetricUniform;

@group(0) @binding(1)
var depth_tex: texture_depth_2d;

@group(0) @binding(2)
var shadow_map: texture_depth_2d_array;

@group(0) @binding(3)
var shadow_sampler: sampler_comparison;

@group(0) @binding(4)
var history_tex: texture_2d<f32>;

@group(0) @binding(5)
var linear_sampler: sampler;

struct VolOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vol_vs(@builtin(vertex_index) vid: u32) -> VolOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: VolOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn reconstruct_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world_h = vol_u.inv_view_proj * ndc;
    return world_h.xyz / max(abs(world_h.w), 1e-5) * sign(world_h.w);
}

/// Henyey-Greenstein Mie forward-scattering phase function (`g` in 0.65..0.82 creates golden crepuscular shafts).
fn hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 0.04);
    return (1.0 - g2) / (12.5663706 * pow(denom, 1.5));
}

fn sample_csm_point(world_pos: vec3<f32>, dist_cam: f32) -> f32 {
    let use_far = dist_cam > 34.0;
    let lp = select(
        vol_u.light_view_proj * vec4<f32>(world_pos, 1.0),
        vol_u.light_view_proj_far * vec4<f32>(world_pos, 1.0),
        use_far,
    );
    let proj = lp.xyz / max(lp.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.002 || uv.x > 0.998 || uv.y < 0.002 || uv.y > 0.998 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let layer = select(0, 1, use_far);
    let bias = select(0.0012, 0.0020, use_far);
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, layer, proj.z - bias);
}

@fragment
fn vol_fs(input: VolOut) -> @location(0) vec4<f32> {
    let dim_id = u32(vol_u.params.z + 0.5);
    let day = clamp(vol_u.params.x, 0.0, 1.0);
    let sunset = clamp(vol_u.params.y, 0.0, 1.0);
    let rain = clamp(vol_u.sun_dir_rain.w, 0.0, 1.0);

    if (dim_id != 0u || day <= 0.02 || rain >= 0.94) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let full_dims = vec2<i32>(textureDimensions(depth_tex, 0));
    let full_dims_f = max(vec2<f32>(full_dims), vec2<f32>(1.0));
    let px = clamp(vec2<i32>(floor(input.uv * full_dims_f)), vec2<i32>(0), full_dims - vec2<i32>(1));
    let depth = textureLoad(depth_tex, px, 0);

    let cam_pos = vol_u.camera_pos.xyz;
    let far_pt = reconstruct_world_pos(input.uv, select(depth, 0.9995, depth >= 0.99985));
    let ray_vec = far_pt - cam_pos;
    let ray_len = length(ray_vec);
    let ray_dir = ray_vec / max(ray_len, 1e-4);

    let sun_dir = normalize(vol_u.sun_dir_rain.xyz);
    let cos_theta = dot(ray_dir, sun_dir);
    let phase = hg_phase(cos_theta, 0.76) * 0.65 + hg_phase(cos_theta, 0.35) * 0.35;

    // Temporal IGN blue-noise jitter along ray to turn 16 steps into silky volumetric fog
    let frame_idx = vol_u.camera_pos.w;
    let jitter_px = input.pos.xy + vec2<f32>(frame_idx * 5.588238, frame_idx * 3.172911);
    let ign = fract(52.9829189 * fract(dot(jitter_px, vec2<f32>(0.06711056, 0.00583715))));

    let max_dist = min(ray_len, 84.0);
    let step_size = max_dist / 16.0;
    var scatter = 0.0;

    for (var i = 0; i < 16; i++) {
        let t = (f32(i) + ign) * step_size;
        let sample_pos = cam_pos + ray_dir * t;
        let lit = sample_csm_point(sample_pos, t);
        // Gentle altitude density falloff so valley & forest shafts glow richest near tree canopies
        let height_density = exp(-max(sample_pos.y - 68.0, 0.0) * 0.015);
        scatter += lit * height_density * step_size;
    }

    let norm_scatter = (scatter / 84.0) * phase;
    let shaft_col = mix(
        vec3<f32>(1.00, 0.88, 0.68),
        vec3<f32>(1.18, 0.58, 0.24),
        clamp(sunset * 0.85, 0.0, 1.0),
    );
    let intensity = day * (1.0 - rain * 0.88) * mix(0.24, 0.44, sunset);
    let curr_rgb = clamp(shaft_col * norm_scatter * intensity, vec3<f32>(0.0), vec3<f32>(0.55));

    let hist_valid = vol_u.params.w > 0.5;
    if (!hist_valid) {
        return vec4<f32>(curr_rgb, 1.0);
    }
    let hist_rgb = textureSampleLevel(history_tex, linear_sampler, input.uv, 0.0).rgb;
    let blended = mix(hist_rgb, curr_rgb, 0.24);
    return vec4<f32>(blended, 1.0);
}
