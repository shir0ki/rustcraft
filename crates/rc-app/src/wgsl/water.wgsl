// Water refraction, Beer-Lambert absorption, shoreline foam, and screen-space reflections (SSR).

/// W75/W76: Reconstruct world-space position from `scene_opaque_depth` UV + depth.
fn reconstruct_opaque_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world_h = globals.inv_view_proj * ndc;
    return world_h.xyz / max(abs(world_h.w), 1e-5) * sign(world_h.w);
}

fn load_opaque_depth_uv(uv: vec2<f32>, dims: vec2<f32>) -> f32 {
    let max_px = vec2<i32>(max(i32(dims.x) - 1, 0), max(i32(dims.y) - 1, 0));
    let px = clamp(vec2<i32>(floor(uv * dims)), vec2<i32>(0), max_px);
    return textureLoad(scene_opaque_depth, px, 0);
}

/// Approximate inverse of `filmic_tonemap` so refracted & SSR colors stay brightness-matched after final tonemap.
fn inv_filmic_tonemap(c: vec3<f32>) -> vec3<f32> {
    let clamped = clamp(c, vec3<f32>(0.0), vec3<f32>(0.985));
    return clamped / max(vec3<f32>(1.04) - clamped * 0.80, vec3<f32>(0.18));
}

/// Sample `scene_opaque_color` with subtle roughness-scaled 4-tap filter for glossy SSR surfaces.
fn sample_opaque_color_rough(uv: vec2<f32>, roughness: f32, frag_xy: vec2<f32>) -> vec3<f32> {
    if (roughness <= 0.08) {
        return textureSampleLevel(scene_opaque_color, env_sampler_clamp, uv, 0.0).rgb;
    }
    let dims = max(vec2<f32>(textureDimensions(scene_opaque_color, 0)), vec2<f32>(1.0));
    let spread = clamp((roughness - 0.08) * 14.0, 0.5, 4.5) / dims;
    let ign = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715))));
    let a = ign * 6.2831853;
    let cs = cos(a);
    let sn = sin(a);
    let d1 = vec2<f32>(cs, sn) * spread;
    let d2 = vec2<f32>(-sn, cs) * spread;
    var acc = textureSampleLevel(scene_opaque_color, env_sampler_clamp, clamp(uv + d1, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
    acc += textureSampleLevel(scene_opaque_color, env_sampler_clamp, clamp(uv - d1, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
    acc += textureSampleLevel(scene_opaque_color, env_sampler_clamp, clamp(uv + d2, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
    acc += textureSampleLevel(scene_opaque_color, env_sampler_clamp, clamp(uv - d2, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
    return acc * 0.25;
}

/// W76: Real-time Screen-Space Reflections (16 adaptive exponential steps + 4-step binary refinement + IGN jitter).
/// Returns `vec4(linear_reflected_rgb, confidence)` where `confidence` fades smoothly at screen edges & thickness limits.
fn trace_ssr(
    world_pos: vec3<f32>,
    geom_n: vec3<f32>,
    reflect_dir: vec3<f32>,
    view_dir: vec3<f32>,
    frag_xy: vec2<f32>,
    roughness: f32,
) -> vec4<f32> {
    if (!OPT_SSR_ENABLED) {
        return vec4<f32>(0.0);
    }
    let dims = max(vec2<f32>(textureDimensions(scene_opaque_depth, 0)), vec2<f32>(1.0));
    let facing_fade = smoothstep(-0.32, 0.18, dot(reflect_dir, -view_dir));
    if (facing_fade <= 0.01) {
        return vec4<f32>(0.0);
    }

    let ign = fract(52.9829189 * fract(dot(frag_xy + vec2<f32>(fract(globals.sun_dir_time.w * 7.3) * 31.0), vec2<f32>(0.06711056, 0.00583715))));
    let start_pos = world_pos + geom_n * 0.045 + reflect_dir * (0.08 + ign * 0.14);

    var t_prev = 0.0;
    var t_curr = 0.0;
    var step_len = 0.22;
    var hit = false;
    var hit_uv = vec2<f32>(0.5);
    var hit_thickness = 0.0;

    for (var i = 0; i < 16; i++) {
        t_prev = t_curr;
        t_curr += step_len;
        step_len *= 1.22;

        let p = start_pos + reflect_dir * t_curr;
        let clip = globals.view_proj * vec4<f32>(p, 1.0);
        if (clip.w <= 0.05) {
            break;
        }
        let ndc = clip.xyz / clip.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if (uv.x < 0.002 || uv.x > 0.998 || uv.y < 0.002 || uv.y > 0.998 || ndc.z <= 0.0 || ndc.z >= 0.9998) {
            break;
        }

        let scene_d = load_opaque_depth_uv(uv, dims);
        if (scene_d <= 0.0001 || scene_d >= 0.99985) {
            continue;
        }
        if (ndc.z > scene_d) {
            let scene_p = reconstruct_opaque_world_pos(uv, scene_d);
            let max_thick = max(step_len * 1.9, 0.85);
            let gap = length(p - scene_p);
            if (gap < max_thick) {
                hit = true;
                hit_uv = uv;
                hit_thickness = gap / max_thick;
                break;
            }
        }
    }

    if (!hit) {
        return vec4<f32>(0.0);
    }

    // 4-step binary search refinement between `t_prev` and `t_curr`
    var lo = t_prev;
    var hi = t_curr;
    for (var b = 0; b < 4; b++) {
        let mid = 0.5 * (lo + hi);
        let mp = start_pos + reflect_dir * mid;
        let mclip = globals.view_proj * vec4<f32>(mp, 1.0);
        if (mclip.w <= 0.05) {
            break;
        }
        let mndc = mclip.xyz / mclip.w;
        let muv = vec2<f32>(mndc.x * 0.5 + 0.5, 0.5 - mndc.y * 0.5);
        if (muv.x < 0.002 || muv.x > 0.998 || muv.y < 0.002 || muv.y > 0.998) {
            break;
        }
        let md = load_opaque_depth_uv(muv, dims);
        if (md > 0.0001 && md < 0.99985 && mndc.z > md) {
            hi = mid;
            hit_uv = muv;
        } else {
            lo = mid;
        }
    }

    let edge = min(min(hit_uv.x, 1.0 - hit_uv.x), min(hit_uv.y, 1.0 - hit_uv.y));
    let edge_fade = smoothstep(0.0, 0.12, edge);
    let dist_fade = 1.0 - smoothstep(26.0, 44.0, hi);
    let thick_fade = 1.0 - smoothstep(0.65, 1.0, hit_thickness);
    let confidence = clamp(edge_fade * dist_fade * thick_fade * facing_fade, 0.0, 1.0);
    let hit_rgb = inv_filmic_tonemap(sample_opaque_color_rough(hit_uv, roughness, frag_xy));
    return vec4<f32>(hit_rgb, confidence);
}


// W75/W76: Physical Water Refraction + Beer-Lambert Volume Absorption + Shoreline Contact Foam + SSR
fn shade_pbr_water(
    world_pos: vec3<f32>,
    clip_pos: vec4<f32>,
    biome_tint: vec3<f32>,
    n: vec3<f32>,
    geom_n: vec3<f32>,
    view_dir: vec3<f32>,
    sun_dir: vec3<f32>,
    sun_col: vec3<f32>,
    dist: f32,
    time: f32,
    day: f32,
    rain: f32,
    shadow: f32,
    sky_factor: f32,
) -> vec3<f32> {
    let screen_dims = max(vec2<f32>(textureDimensions(scene_opaque_color, 0)), vec2<f32>(1.0));
    let screen_uv = clamp(clip_pos.xy / screen_dims, vec2<f32>(0.002), vec2<f32>(0.998));
    let refract_scale = clamp(0.030 / max(dist * 0.12 + 0.45, 0.45), 0.003, 0.036);
    let refract_uv = clamp(screen_uv + n.xz * refract_scale, vec2<f32>(0.002), vec2<f32>(0.998));

    let raw_bg_d = load_opaque_depth_uv(screen_uv, screen_dims);
    let ref_bg_d = load_opaque_depth_uv(refract_uv, screen_dims);
    // Strictly reject refracted taps that hit foreground geometry above/in front of the water surface
    let valid_refract = (ref_bg_d > clip_pos.z + 1e-5) && (ref_bg_d < 0.9999);
    let final_uv = select(screen_uv, refract_uv, valid_refract);
    let final_bg_d = select(raw_bg_d, ref_bg_d, valid_refract);

    var water_thickness = 18.0;
    var vertical_depth = 18.0;
    if (final_bg_d > 0.0001 && final_bg_d < 0.99985) {
        let bg_world = reconstruct_opaque_world_pos(final_uv, final_bg_d);
        water_thickness = max(length(bg_world - world_pos), 0.0);
        vertical_depth = max(world_pos.y - bg_world.y, 0.0);
    }

    // Beer-Lambert exponential absorption: crystal-clear shallows (0.5m) -> deep emerald-azure ocean (15m+)
    let transmittance = exp(-water_thickness * vec3<f32>(0.42, 0.14, 0.08));
    let bg_tonemapped = textureSampleLevel(scene_opaque_color, env_sampler_clamp, final_uv, 0.0).rgb;
    let bg_linear = inv_filmic_tonemap(bg_tonemapped);

    let cp = world_pos.xz * 1.45 + vec2<f32>(time * 0.6, -time * 0.45);
    let c1 = value_noise(cp);
    let c2 = value_noise(cp * 1.9 - vec2<f32>(time * 0.5, time * 0.7));
    let caustic = pow(clamp(c1 * c2 * 2.2, 0.0, 1.0), 3.0) * day * shadow * 0.52 * (1.0 - rain * 0.6);

    let biome_deep = mix(vec3<f32>(0.020, 0.140, 0.240), biome_tint * vec3<f32>(0.22, 0.46, 0.52), 0.45);
    let deep_water_col = biome_deep * (0.16 + 0.84 * day) * max(sky_factor, 0.16);
    var water_body = (bg_linear + vec3<f32>(0.28, 0.62, 0.78) * caustic) * transmittance
        + deep_water_col * (vec3<f32>(1.0) - transmittance);

    // Shoreline & obstacle contact foam when depth < 0.28 blocks
    let contact_depth = min(vertical_depth, water_thickness);
    if (contact_depth < 0.28 && final_bg_d > 0.0001 && final_bg_d < 0.99985) {
        let foam_edge = 1.0 - smoothstep(0.015, 0.28, contact_depth);
        let wave_pulse = 0.52 + 0.48 * sin(time * 3.0 - contact_depth * 22.0 + value_noise(world_pos.xz * 3.6) * 4.5);
        let foam_noise = smoothstep(0.30, 0.72, value_noise(world_pos.xz * 4.6 + vec2<f32>(time * 0.42, -time * 0.34)));
        let foam_mask = clamp(foam_edge * (0.42 + 0.58 * wave_pulse * foam_noise), 0.0, 0.92);
        let foam_col = mix(vec3<f32>(0.28, 0.35, 0.46), vec3<f32>(0.94, 0.97, 1.00), day) * max(sky_factor, 0.24);
        water_body = mix(water_body, foam_col, foam_mask);
    }

    // W76: Water Screen-Space Reflections blended smoothly into sky reflection via Fresnel
    let water_refl_dir = reflect(-view_dir, n);
    let sky_refl = sky_color(water_refl_dir, true);
    let water_ssr = trace_ssr(world_pos, geom_n, water_refl_dir, view_dir, clip_pos.xy, 0.05);
    let refl = mix(sky_refl, water_ssr.rgb, water_ssr.a);

    let half_v = normalize(sun_dir + view_dir);
    let spec = pow(max(dot(n, half_v), 0.0), 180.0) * shadow * day * (1.0 - rain * 0.7);
    let moon_half = normalize(-sun_dir + view_dir);
    let moon_spec = pow(max(dot(n, moon_half), 0.0), 96.0) * (1.0 - day) * (1.0 - rain * 0.75) * 0.42;
    let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 4.0);

    return mix(water_body, refl, clamp(0.06 + fresnel * 0.84, 0.06, 0.92))
        + sun_col * spec * 1.65
        + vec3<f32>(0.55, 0.70, 0.98) * moon_spec;
}
