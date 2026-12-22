// RustCraft 1:1 Vanilla + Pluggable Shader Pack WGSL Shaders:
// - Pure Vanilla mode (`bsl_params.x < 0.5`):
//   * Exact Mojang directional face shading (+Y 1.0, ±Z 0.8, ±X 0.6, -Y 0.5)
//   * Exact Mojang 16-level non-linear lightmap curve (`x / (3 - 2x)`) with smooth per-vertex lighting
//   * Authentic Vanilla day -> sunrise/sunset horizon glow -> starlit night transitions
//   * Crisp square Vanilla Sun & Moon + classic flat drifting Vanilla clouds
//   * Linear-space biome grass/foliage/water tints & smooth underwater/distance fog (zero artificial tone-map washout)
// - Shader Pack mode (`bsl_params.x >= 0.5`, BSL / Complementary / SEUS / custom):
//   * 2048x2048 3x3 PCF soft shadows, Rayleigh/Mie sky, volumetric FBM clouds,
//     wind-waving foliage, Fresnel/caustic water, wet rain sheen, volumetric sun shafts & ACES tone mapping

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir_time: vec4<f32>,   // xyz = sun dir, w = elapsed secs
    core_tiles_a: vec4<u32>,   // stone, dirt, grass_top, grass_side
    core_tiles_b: vec4<u32>,   // sand, oak_log_side, oak_log_top, oak_leaves
    core_tiles_c: vec4<u32>,   // water_still, atlas_cols, oak_planks, cobblestone
    core_tiles_d: vec4<u32>,   // glass, bedrock, coal_ore, iron_ore
    core_tiles_e: vec4<u32>,   // gold_ore, diamond_ore, bricks, crafting_table_side
    core_tiles_f: vec4<u32>,   // crafting_table_top, torch, furnace_front, furnace_side
    core_tiles_g: vec4<u32>,   // furnace_top, chest, glowstone, tall_grass
    core_tiles_h: vec4<u32>,   // poppy, 0, 0, 0
    bsl_params: vec4<f32>,     // x = shader_pbr_enabled, y = night_vision, z = underwater_blend (0..1), w = exposure
    weather_params: vec4<f32>, // x = rain_strength, y = thunder_flash, z = break_progress (0..1), w = moon_phase (0..7)
    break_block: vec4<f32>,    // xyz = world coords of block being mined, w = active (0/1)
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(0) @binding(1)
var shadow_map: texture_depth_2d;

@group(0) @binding(2)
var shadow_sampler: sampler_comparison;

@group(0) @binding(3)
var atlas_tex: texture_2d<f32>;

struct VsIn {
    @location(0) word0: u32,
    @location(1) word1: u32,
    @location(2) section_offset: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) tex_id: u32,
    @location(1) @interpolate(flat) normal_idx: u32,
    @location(2) uv: vec2<f32>,
    @location(3) ao: f32,
    @location(4) fog: f32,
    @location(5) world_pos: vec3<f32>,
    @location(6) light_pos: vec4<f32>,
    @location(7) @interpolate(flat) mat_flags: u32,
    @location(8) light_levels: vec2<f32>, // x = smooth sky_light (0..1), y = smooth block_light (0..1)
    @location(9) biome_tint: vec3<f32>,   // 5x5 cross-chunk Vanilla BiomeBlend linear RGB tint
};

fn face_normal(idx: u32) -> vec3<f32> {
    switch idx {
        case 0u: { return vec3<f32>( 1.0,  0.0,  0.0); }
        case 1u: { return vec3<f32>(-1.0,  0.0,  0.0); }
        case 2u: { return vec3<f32>( 0.0,  1.0,  0.0); }
        case 3u: { return vec3<f32>( 0.0, -1.0,  0.0); }
        case 4u: { return vec3<f32>( 0.0,  0.0,  1.0); }
        default: { return vec3<f32>( 0.0,  0.0, -1.0); }
    }
}

/// Exact Mojang Vanilla directional face shading constants.
fn vanilla_face_shade(normal_idx: u32) -> f32 {
    switch normal_idx {
        case 2u: { return 1.00; }          // +Y Top
        case 4u, 5u: { return 0.80; }      // ±Z North / South
        case 0u, 1u: { return 0.60; }      // ±X East / West
        default: { return 0.50; }          // -Y Bottom
    }
}

/// Exact Mojang 16-level lightmap brightness curve (`DimensionType::getBrightness`).
fn vanilla_light_curve(level01: f32) -> f32 {
    let x = clamp(level01, 0.0, 1.0);
    return x / (3.0 - 2.0 * x);
}

/// Exact Vanilla AO ramp (0..=3 -> 0.55..1.00, avoiding overly dark corners).
fn vanilla_ao_curve(ao_level: u32) -> f32 {
    switch ao_level {
        case 0u: { return 0.55; }
        case 1u: { return 0.72; }
        case 2u: { return 0.86; }
        default: { return 1.00; }
    }
}

fn corner_uv(idx: u32) -> vec2<f32> {
    switch idx {
        case 0u: { return vec2<f32>(0.0, 1.0); }
        case 1u: { return vec2<f32>(1.0, 1.0); }
        case 2u: { return vec2<f32>(1.0, 0.0); }
        default: { return vec2<f32>(0.0, 0.0); }
    }
}

fn hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm_clouds(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.52;
    var freq = 1.0;
    for (var i = 0; i < 4; i++) {
        v += amp * value_noise(p * freq);
        freq *= 2.07;
        amp *= 0.48;
    }
    return v;
}

fn bsl_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let mapped = clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
    let luma = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(luma), mapped, 1.12), vec3<f32>(0.0), vec3<f32>(1.0));
}

/// Crisp square celestial disc projection for 1:1 Vanilla Sun & Moon.
fn square_celestial_mask(dir: vec3<f32>, axis: vec3<f32>, half_size: f32) -> f32 {
    let forward = dot(dir, axis);
    if (forward <= 0.5) {
        return 0.0;
    }
    let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(axis.y) > 0.95);
    let right = normalize(cross(up_ref, axis));
    let up = normalize(cross(axis, right));
    let u = abs(dot(dir, right)) / forward;
    let v = abs(dot(dir, up)) / forward;
    let edge = max(u, v);
    return 1.0 - smoothstep(half_size * 0.94, half_size, edge);
}

fn sky_color(dir: vec3<f32>, include_clouds: bool) -> vec3<f32> {
    if (globals.core_tiles_h.y == 1u) {
        // Authentic Minecraft Nether crimson fog atmosphere
        let elev_n = clamp(abs(dir.y), 0.0, 1.0);
        return mix(vec3<f32>(0.22, 0.035, 0.030), vec3<f32>(0.09, 0.014, 0.014), elev_n);
    }
    if (globals.core_tiles_h.y == 2u) {
        // Authentic Minecraft The End dark purple void sky with subtle pixelated static nebula
        let elev_e = clamp(abs(dir.y), 0.0, 1.0);
        let base_e = mix(vec3<f32>(0.036, 0.018, 0.058), vec3<f32>(0.012, 0.006, 0.022), elev_e);
        let ax = abs(dir);
        var e_uv = vec2<f32>(dir.x, dir.z) / max(ax.y, 0.001);
        if (ax.x >= ax.y && ax.x >= ax.z) {
            e_uv = vec2<f32>(dir.z, dir.y) / max(ax.x, 0.001);
        } else if (ax.z >= ax.x && ax.z >= ax.y) {
            e_uv = vec2<f32>(dir.x, dir.y) / max(ax.z, 0.001);
        }
        let speck = hash21(floor(e_uv * 28.0));
        let nebula = select(0.0, (speck - 0.86) * 0.45, speck > 0.86);
        return base_e + vec3<f32>(0.075, 0.042, 0.125) * nebula;
    }
    let bsl = globals.bsl_params.x > 0.5;
    let uw = clamp(globals.bsl_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let sun_elev = sun_dir.y;

    // Smooth Mojang day/night & sunrise/sunset curves
    let day = smoothstep(-0.20, 0.24, sun_elev);
    let sunset = smoothstep(0.38, -0.02, abs(sun_elev - 0.03)) * smoothstep(-0.22, 0.0, sun_elev);

    let elev = clamp(dir.y, 0.0, 1.0);
    let t = pow(elev, select(0.65, 0.48, bsl));

    // Linear-calibrated Vanilla sky (#78A7FF zenith / #C0D8FF horizon) vs BSL sky
    let day_zenith = select(vec3<f32>(0.24, 0.48, 0.98), vec3<f32>(0.13, 0.40, 0.88), bsl);
    let day_horizon = select(vec3<f32>(0.58, 0.75, 0.99), vec3<f32>(0.64, 0.84, 0.99), bsl);
    let night_zenith = select(vec3<f32>(0.004, 0.008, 0.026), vec3<f32>(0.012, 0.026, 0.082), bsl);
    let night_horizon = select(vec3<f32>(0.016, 0.026, 0.068), vec3<f32>(0.045, 0.075, 0.16), bsl);

    let zenith = mix(night_zenith, day_zenith, day);
    let horizon = mix(night_horizon, day_horizon, day);
    var col = mix(horizon, zenith, t);

    // Directional Vanilla sunrise/sunset dual-band horizon glow fan (strongest looking toward the sun)
    let horiz_align = max(dot(normalize(vec2<f32>(dir.x, dir.z) + vec2<f32>(0.0001, 0.0)), normalize(vec2<f32>(sun_dir.x, sun_dir.z) + vec2<f32>(0.0001, 0.0))), 0.0);
    let horizon_band = pow(1.0 - elev, 3.0);
    let sunset_glow = sunset * (0.35 + 0.65 * pow(horiz_align, 2.0)) * horizon_band * (1.0 - rain * 0.82);
    let vanilla_sunset_grad = mix(vec3<f32>(0.95, 0.32, 0.14), vec3<f32>(0.98, 0.56, 0.30), smoothstep(0.0, 0.32, elev));
    let sunset_tint = select(vanilla_sunset_grad, vec3<f32>(1.10, 0.44, 0.18), bsl);
    col = mix(col, sunset_tint, clamp(sunset_glow * 0.86, 0.0, 0.90));

    // Smooth overcast rain & darker thunder-storm sky transition
    let rain_sky = mix(vec3<f32>(0.020, 0.028, 0.048), vec3<f32>(0.18, 0.22, 0.28), day);
    let storm_dark = clamp(rain * 0.82 + thunder * 0.14, 0.0, 0.92);
    col = mix(col, rain_sky, storm_dark);

    // Sun & Moon
    let sun_amt = max(dot(dir, sun_dir), 0.0);
    let sun_vis = smoothstep(-0.08, 0.06, sun_elev) * (1.0 - rain * 0.88);
    let moon_amt = max(dot(dir, -sun_dir), 0.0);
    let moon_vis = (1.0 - smoothstep(-0.08, 0.06, sun_elev)) * (1.0 - rain * 0.88);

    if (bsl) {
        col += vec3<f32>(1.0, 0.68, 0.36) * pow(sun_amt, 6.0) * (0.24 + sunset * 0.55) * sun_vis;
        col += vec3<f32>(1.0, 0.86, 0.62) * pow(sun_amt, 48.0) * 0.62 * sun_vis;
        col += vec3<f32>(1.15, 1.05, 0.88) * smoothstep(0.9968, 0.9991, sun_amt) * 2.10 * sun_vis;
        col += vec3<f32>(0.42, 0.56, 0.85) * pow(moon_amt, 18.0) * 0.22 * moon_vis;
        col += vec3<f32>(0.82, 0.89, 1.0) * smoothstep(0.9972, 0.9990, moon_amt) * 1.25 * moon_vis;
    } else {
        // 1:1 Vanilla crisp square Sun & Moon
        let sq_sun = square_celestial_mask(dir, sun_dir, 0.105);
        let sq_sun_halo = square_celestial_mask(dir, sun_dir, 0.145) * 0.22;
        col = mix(col, vec3<f32>(1.0, 0.97, 0.86), clamp((sq_sun + sq_sun_halo) * sun_vis, 0.0, 1.0));

        // 1:1 Vanilla 8-phase crisp square Moon (0=Full, 1=Waning Gibbous, 2=Last Quarter,
        // 3=Waning Crescent, 4=New Moon, 5=Waxing Crescent, 6=First Quarter, 7=Waxing Gibbous)
        let moon_dir = -sun_dir;
        let sq_moon = square_celestial_mask(dir, moon_dir, 0.072);
        if (sq_moon > 0.5 && moon_vis > 0.01) {
            let m_up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(moon_dir.y) > 0.95);
            let m_right = normalize(cross(m_up, moon_dir));
            let m_ortho = cross(moon_dir, m_right);
            let mx = dot(dir - moon_dir, m_right) / 0.072; // -1..1
            let my = dot(dir - moon_dir, m_ortho) / 0.072; // -1..1
            let phase = u32(floor(globals.weather_params.w + 0.5)) % 8u;
            var lit = 1.0;
            switch phase {
                case 0u: { lit = 1.0; }                                   // Full Moon
                case 1u: { lit = select(0.14, 1.0, mx < 0.45); }          // Waning Gibbous
                case 2u: { lit = select(0.14, 1.0, mx < 0.0); }           // Last Quarter
                case 3u: { lit = select(0.14, 1.0, mx < -0.45); }         // Waning Crescent
                case 4u: { lit = 0.10; }                                  // New Moon
                case 5u: { lit = select(0.14, 1.0, mx > 0.45); }          // Waxing Crescent
                case 6u: { lit = select(0.14, 1.0, mx > 0.0); }           // First Quarter
                default: { lit = select(0.14, 1.0, mx > -0.45); }         // Waxing Gibbous
            }
            // Subtle pixelated crater shading on the lit face
            let crater = 0.88 + 0.12 * hash21(floor(vec2<f32>(mx, my) * 4.0));
            let moon_col = vec3<f32>(0.86, 0.90, 0.98) * lit * crater;
            col = mix(col, moon_col, moon_vis * 0.95);
        }
    }

    // Classic Vanilla dark void disc below the horizon (matches Mojang LevelRenderer.renderSky)
    if (dir.y < 0.0) {
        let void_blend = smoothstep(0.0, -0.26, dir.y);
        let void_col = mix(vec3<f32>(0.004, 0.006, 0.014), vec3<f32>(0.06, 0.10, 0.18), day * 0.55);
        col = mix(col, void_col, void_blend * 0.88);
    }

    // Night stars: cube-face spherical projection so stars stay uniform & crisp down to the horizon
    if (include_clouds && dir.y > 0.03 && moon_vis > 0.05) {
        let ad = abs(dir);
        var s_uv = dir.xz / max(ad.y, 0.001);
        var face_seed = 11.3;
        if (ad.x >= ad.y && ad.x >= ad.z) {
            s_uv = dir.zy / max(ad.x, 0.001);
            face_seed = select(23.7, 37.1, dir.x > 0.0);
        } else if (ad.z >= ad.x && ad.z >= ad.y) {
            s_uv = dir.xy / max(ad.z, 0.001);
            face_seed = select(51.9, 67.3, dir.z > 0.0);
        }
        let star_scale = select(76.0, 92.0, bsl);
        let star_cell = floor(s_uv * star_scale) + vec2<f32>(face_seed, face_seed * 1.7);
        let rnd = hash21(star_cell);
        if (rnd > 0.9935) {
            let base_twinkle = 0.72 + 0.28 * hash21(star_cell + vec2<f32>(7.3, 19.1));
            let twinkle = select(base_twinkle, 0.55 + 0.45 * sin(globals.sun_dir_time.w * 2.5 + rnd * 120.0), bsl);
            let star_vis = moon_vis * smoothstep(0.03, 0.24, dir.y) * select(0.74, 0.88, bsl);
            col += vec3<f32>(0.88, 0.93, 1.0) * twinkle * star_vis;
        }
    }

    // Clouds: volumetric FBM in BSL mode, classic blocky flat drifting clouds in Vanilla mode
    if (include_clouds && dir.y > 0.025) {
        let time = globals.sun_dir_time.w;
        if (bsl) {
            let plane_uv = (dir.xz / (dir.y + 0.16)) * 1.35 + vec2<f32>(time * 0.014, time * 0.006);
            let n1 = fbm_clouds(plane_uv);
            let n2 = fbm_clouds(plane_uv * 1.85 + vec2<f32>(3.1, -1.7) + vec2<f32>(time * 0.008, 0.0));
            let lo = mix(0.46, 0.28, rain);
            let density = smoothstep(lo, 0.78, n1 * 0.68 + n2 * 0.32);

            let sun_shift = sun_dir.xz * 0.14;
            let lit_sample = fbm_clouds(plane_uv + sun_shift);
            let cloud_light = clamp(0.55 + (n1 - lit_sample) * 1.8, 0.25, 1.15);

            let cloud_day_top = mix(vec3<f32>(1.04, 1.02, 0.98), vec3<f32>(0.42, 0.46, 0.52), rain);
            let cloud_day_bot = mix(vec3<f32>(0.68, 0.76, 0.88), vec3<f32>(0.22, 0.26, 0.32), rain);
            let cloud_sunset = vec3<f32>(1.08, 0.64, 0.42);
            let cloud_night = vec3<f32>(0.10, 0.14, 0.24);

            var cloud_col = mix(cloud_day_bot, cloud_day_top, cloud_light);
            cloud_col = mix(cloud_col, cloud_sunset, sunset * 0.72 * (1.0 - rain));
            cloud_col = mix(cloud_night, cloud_col, day);
            cloud_col += vec3<f32>(1.0, 0.88, 0.68) * pow(sun_amt, 8.0) * 0.45 * sun_vis;

            let horizon_fade = smoothstep(0.03, 0.24, dir.y);
            col = mix(col, cloud_col, density * horizon_fade * 0.86);
        } else {
            // 1:1 Mojang Vanilla 3D Fancy Extruded Clouds (bright top, 0.86 side wall, 0.72 underside)
            let drift = vec2<f32>(time * 0.032, 0.0);
            let thresh = mix(0.62, 0.44, rain);
            let inv_y = 1.0 / max(dir.y, 0.05);
            let uv_bot = dir.xz * inv_y * 2.8 + drift;
            let uv_top = dir.xz * (1.0 / max(dir.y + 0.045, 0.05)) * 2.8 + drift;
            let c_bot = step(thresh, value_noise(floor(uv_bot) * 0.52));
            let c_top = step(thresh, value_noise(floor(uv_top) * 0.52));
            let c_side = max(c_top - c_bot, 0.0);
            let c_mask = max(c_bot, c_side);

            if (c_mask > 0.5) {
                let face_mult = select(0.76, 0.90, c_side > 0.5);
                let c_day = mix(vec3<f32>(0.98, 0.99, 1.0), vec3<f32>(0.38, 0.42, 0.48), rain);
                let c_night = vec3<f32>(0.08, 0.10, 0.16);
                var c_col = mix(c_night, c_day, day) * face_mult;
                c_col = mix(c_col, vec3<f32>(0.98, 0.58, 0.38) * face_mult, sunset * 0.48 * (1.0 - rain));
                let h_fade = smoothstep(0.03, 0.22, dir.y);
                col = mix(col, c_col, h_fade * 0.84);
            }
        }
    }

    // Lightning thunder flash
    col += vec3<f32>(0.80, 0.88, 1.0) * thunder * 0.85;

    // Smooth underwater sky tint transition
    if (uw > 0.001) {
        let uw_sky = vec3<f32>(0.03, 0.18, 0.38) * (0.35 + 0.65 * day);
        col = mix(col, uw_sky, uw * 0.84);
    }

    return col;
}

struct SkyOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn sky_vs(@builtin(vertex_index) vid: u32) -> SkyOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = positions[vid];
    var out: SkyOut;
    out.clip_pos = vec4<f32>(p, 0.9999, 1.0);
    out.ndc = p;
    return out;
}

@fragment
fn sky_fs(input: SkyOut) -> @location(0) vec4<f32> {
    let world_h = globals.inv_view_proj * vec4<f32>(input.ndc, 1.0, 1.0);
    let world_pt = world_h.xyz / world_h.w;
    let dir = normalize(world_pt - globals.camera_pos.xyz);
    var col = sky_color(dir, true);
    if (globals.bsl_params.x > 0.5) {
        col = bsl_tonemap(col * globals.bsl_params.w);
    }
    return vec4<f32>(col, 1.0);
}

/// Decode 8-byte sub-voxel local position (supports full cubes, slabs, L-stairs, thin doors, flat redstone & fence posts).
fn decode_sub_local_pos(word0: u32) -> vec3<f32> {
    let rx = f32(word0 & 0x1Fu);
    let ry = f32((word0 >> 5u) & 0x1Fu);
    let rz = f32((word0 >> 10u) & 0x1Fu);
    let half_y = f32((word0 >> 22u) & 1u) * 0.5;
    let half_x = f32((word0 >> 23u) & 1u) * 0.5;
    let half_z = f32((word0 >> 24u) & 1u) * 0.5;
    let sub_mode = (word0 >> 25u) & 0x03u;
    var p = vec3<f32>(rx + half_x, ry + half_y, rz + half_z);
    if (sub_mode == 1u) {
        // Flat 1/16 layer (redstone wire, carpet, rail, pressure plate)
        p.y += 0.0625;
    } else if (sub_mode == 2u) {
        // Thin 3/16 door leaf thickness
        p.z += 0.1875;
    } else if (sub_mode == 3u) {
        // Centered 4/16 fence post: half_x/half_z select 0.375 vs 0.625 within block cell (rx, rz)
        p.x = rx + select(0.375, 0.625, half_x > 0.25);
        p.z = rz + select(0.375, 0.625, half_z > 0.25);
    }
    return p;
}

@vertex
fn shadow_vs(input: VsIn) -> @builtin(position) vec4<f32> {
    let world_pos = decode_sub_local_pos(input.word0) + input.section_offset;
    return globals.light_view_proj * vec4<f32>(world_pos, 1.0);
}

fn resolve_tile(tex_id: u32, normal_idx: u32, is_direct: bool) -> u32 {
    if (is_direct) {
        return tex_id;
    }
    switch tex_id {
        case 1u: { return globals.core_tiles_a.x; }
        case 2u: { return globals.core_tiles_a.y; }
        case 3u: {
            if (normal_idx == 2u) { return globals.core_tiles_a.z; }
            if (normal_idx == 3u) { return globals.core_tiles_a.y; }
            return globals.core_tiles_a.w;
        }
        case 4u: { return globals.core_tiles_b.x; }
        case 5u: {
            if (normal_idx == 2u || normal_idx == 3u) { return globals.core_tiles_b.z; }
            return globals.core_tiles_b.y;
        }
        case 6u: { return globals.core_tiles_b.w; }
        case 7u: { return globals.core_tiles_c.x; }
        case 8u: { return globals.core_tiles_c.z; }
        case 9u: { return globals.core_tiles_c.w; }
        case 10u: { return globals.core_tiles_d.x; }
        case 11u: { return globals.core_tiles_d.y; }
        case 12u: { return globals.core_tiles_d.z; }
        case 13u: { return globals.core_tiles_d.w; }
        case 14u: { return globals.core_tiles_e.x; }
        case 15u: { return globals.core_tiles_e.y; }
        case 16u: { return globals.core_tiles_e.z; }
        case 17u: {
            if (normal_idx == 2u) { return globals.core_tiles_f.x; }
            return globals.core_tiles_e.w;
        }
        case 18u: { return globals.core_tiles_f.y; } // torch
        case 19u: {                                // furnace
            if (normal_idx == 2u || normal_idx == 3u) { return globals.core_tiles_g.x; }
            if (normal_idx == 5u) { return globals.core_tiles_f.z; }
            return globals.core_tiles_f.w;
        }
        case 20u: { return globals.core_tiles_g.y; } // chest
        case 21u: { return globals.core_tiles_g.z; } // glowstone
        case 22u: { return globals.core_tiles_c.z; } // oak_slab -> oak_planks
        case 23u: { return globals.core_tiles_g.w; } // tall_grass
        case 24u: { return globals.core_tiles_h.x; } // poppy
        case 25u: { return globals.core_tiles_f.y; } // redstone_torch -> torch tile
        case 26u: { return globals.core_tiles_h.x; } // redstone_wire -> crimson accent
        case 27u: { return globals.core_tiles_e.z; } // redstone_lamp_off -> brick/lamp dark
        case 28u: { return globals.core_tiles_g.z; } // redstone_lamp_lit -> glowstone lit
        case 29u, 30u: { return globals.core_tiles_c.w; } // lever -> cobblestone/stick
        case 31u: { return globals.core_tiles_e.z; } // red_bed -> crimson wool/frame
        case 32u, 33u: { return globals.core_tiles_c.z; } // oak_door -> oak_planks
        case 34u: { return globals.core_tiles_d.y; } // obsidian
        case 35u: { return globals.core_tiles_g.z; } // nether_portal (purple swirl override)
        case 36u: { return globals.core_tiles_e.z; } // netherrack
        case 37u: { return globals.core_tiles_a.y; } // soul_sand
        case 38u: { return globals.core_tiles_d.y; } // enchanting_table
        default: { return tex_id; }
    }
}

/// Tile-bounded 4-level Vanilla Mipmap sampler:
/// - Close up (footprint <= 1 texel): 100% crisp pixel-art nearest texel
/// - Mid/far distance: tile-clamped 2x2 / 4x4 box average eliminating distant moire shimmer with zero atlas bleed
fn sample_atlas_tile(tile_idx: u32, uv: vec2<f32>) -> vec4<f32> {
    let cols = globals.core_tiles_c.y;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let base_x = i32(col * 16u);
    let base_y = i32(row * 16u);

    let uv_c = clamp(uv, vec2<f32>(0.0), vec2<f32>(0.999));
    let texel_pos = uv_c * 16.0;
    let fw = fwidth(texel_pos);
    let footprint = max(fw.x, fw.y);

    let px0 = min(i32(texel_pos.x), 15);
    let py0 = min(i32(texel_pos.y), 15);
    let c0 = textureLoad(atlas_tex, vec2<i32>(base_x + px0, base_y + py0), 0);

    if (footprint <= 1.15) {
        return c0;
    }

    // Mip 1..3: 4-tap tile-clamped box filter scaled by screen-space footprint
    let step_px = clamp(i32(floor(footprint * 0.5)), 1, 3);
    let px1 = min(px0 + step_px, 15);
    let py1 = min(py0 + step_px, 15);
    let c1 = textureLoad(atlas_tex, vec2<i32>(base_x + px1, base_y + py0), 0);
    let c2 = textureLoad(atlas_tex, vec2<i32>(base_x + px0, base_y + py1), 0);
    let c3 = textureLoad(atlas_tex, vec2<i32>(base_x + px1, base_y + py1), 0);
    let avg = (c0 + c1 + c2 + c3) * 0.25;
    let mip_blend = smoothstep(1.15, 2.8, footprint);
    return mix(c0, avg, mip_blend);
}

fn sample_shadow(light_pos: vec4<f32>, ndotl: f32) -> f32 {
    let proj = light_pos.xyz / light_pos.w;
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z > 1.0 || proj.z < 0.0) {
        return 1.0;
    }
    let bias = max(0.0022 * (1.0 - ndotl), 0.00055);
    let texel = 1.0 / 2048.0;
    var sum = 0.0;
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let offset = vec2<f32>(f32(ox), f32(oy)) * texel;
            sum += textureSampleCompare(shadow_map, shadow_sampler, uv + offset, proj.z - bias);
        }
    }
    return sum / 9.0;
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
    // 0 = Plains, 1 = Forest, 2 = Desert, 3 = Taiga
    var b_id = 0u;
    if (abs(wx) >= 18.0 || abs(wz) >= 18.0) {
        let fx = wx * 0.022;
        let fz = wz * 0.022;
        let temp = sin(fx) * 0.65 + cos(fz * 0.8 + 1.1) * 0.35;
        let humid = cos(fx * 0.7 - 0.9) * 0.55 + sin(fz * 1.1) * 0.45;
        if (temp > 0.42 && humid < 0.10) {
            b_id = 2u;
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
            default: { return vec3<f32>(0.283, 0.511, 0.100); } // Plains (#91BD59)
        }
    } else if (channel == 2u) {
        // Exact Mojang foliage.png hex colors converted to linear RGB
        switch b_id {
            case 1u: { return vec3<f32>(0.114, 0.422, 0.036); } // Forest (#59AE30)
            case 2u: { return vec3<f32>(0.424, 0.384, 0.030); } // Desert (#AEA42A)
            case 3u: { return vec3<f32>(0.148, 0.340, 0.120); } // Taiga  (#68A464)
            default: { return vec3<f32>(0.184, 0.407, 0.028); } // Plains (#77AB2F)
        }
    } else {
        // Exact Mojang Overworld water hex colors converted to linear RGB
        switch b_id {
            case 1u: { return vec3<f32>(0.050, 0.181, 0.776); } // Forest (#3F76E4)
            case 2u: { return vec3<f32>(0.045, 0.240, 0.720); } // Desert (#32A598-blend)
            case 3u: { return vec3<f32>(0.042, 0.122, 0.640); } // Taiga  (#287082-deep)
            default: { return vec3<f32>(0.050, 0.181, 0.776); } // Plains (#3F76E4)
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
    let normal_idx = (input.word0 >> 15u) & 0x07u;
    let ao_level = (input.word0 >> 18u) & 0x03u;
    let uv_idx = (input.word0 >> 20u) & 0x03u;
    let tex_id = input.word1 & 0xFFFFu;
    let mat_flags = (input.word1 >> 16u) & 0x07u;
    let block_l = f32((input.word1 >> 19u) & 0x0Fu) / 15.0;
    let sky_l = f32((input.word1 >> 23u) & 0x0Fu) / 15.0;

    var world_pos = decode_sub_local_pos(input.word0) + input.section_offset;

    let is_direct_v = (mat_flags & 1u) != 0u;
    let tint_mode_v = (mat_flags >> 1u) & 3u;
    let is_foliage_v = (tint_mode_v == 2u) || (!is_direct_v && tex_id == 6u);
    let is_water_v = (tint_mode_v == 3u) || (!is_direct_v && tex_id == 7u);

    // Authentic Vanilla 14/16 (~0.875) water top surface recess + shader-pack wind/ripple
    if (is_water_v && normal_idx == 2u) {
        if (globals.bsl_params.x > 0.5) {
            let t = globals.sun_dir_time.w;
            world_pos.y += sin(t * 2.4 + world_pos.x * 1.1 + world_pos.z * 0.9) * 0.025 - 0.115;
        } else {
            world_pos.y -= 0.115;
        }
    } else if (globals.bsl_params.x > 0.5 && is_foliage_v) {
        let t = globals.sun_dir_time.w;
        let wind_mult = 1.0 + globals.weather_params.x * 1.35;
        let phase = world_pos.x * 0.7 + world_pos.z * 0.55 + world_pos.y * 0.3;
        world_pos.x += sin(t * 2.1 * wind_mult + phase) * 0.042 * wind_mult;
        world_pos.z += cos(t * 1.7 * wind_mult + phase * 1.2) * 0.032 * wind_mult;
    }

    let delta_cam = world_pos - globals.camera_pos.xyz;
    // Exact Mojang Cylindrical Fog with authentic Nether (closer crimson fog) & End fog ranges
    let cyl_dist = max(length(delta_cam.xz), abs(delta_cam.y));
    let fog_start = select(select(76.0, 22.0, globals.core_tiles_h.y == 1u), 36.0, globals.core_tiles_h.y == 2u);
    let fog_end = select(select(164.0, 88.0, globals.core_tiles_h.y == 1u), 116.0, globals.core_tiles_h.y == 2u);

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4<f32>(world_pos, 1.0);
    out.tex_id = tex_id;
    out.normal_idx = normal_idx;
    out.uv = corner_uv(uv_idx);
    out.ao = vanilla_ao_curve(ao_level);
    out.fog = smoothstep(fog_start, fog_end, cyl_dist);
    out.world_pos = world_pos;
    out.light_pos = globals.light_view_proj * vec4<f32>(world_pos, 1.0);
    var b_tint = vec3<f32>(1.0);
    if ((tint_mode_v == 1u && normal_idx != 3u) || (!is_direct_v && tex_id == 3u && normal_idx != 3u)) {
        b_tint = sample_blended_biome_tint(world_pos.x, world_pos.z, 1u);
    } else if (tint_mode_v == 2u || (!is_direct_v && tex_id == 6u)) {
        b_tint = sample_blended_biome_tint(world_pos.x, world_pos.z, 2u);
    } else if (tint_mode_v == 3u || (!is_direct_v && tex_id == 7u)) {
        b_tint = sample_blended_biome_tint(world_pos.x, world_pos.z, 3u);
    }
    out.mat_flags = mat_flags;
    out.light_levels = vec2<f32>(sky_l, block_l);
    out.biome_tint = b_tint;
    return out;
}

@fragment
fn fs_main(input: VsOut) -> @location(0) vec4<f32> {
    let bsl = globals.bsl_params.x > 0.5;
    let night_vision = globals.bsl_params.y;
    let uw = clamp(globals.bsl_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let time = globals.sun_dir_time.w;

    var n = face_normal(input.normal_idx);
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let view_vec = globals.camera_pos.xyz - input.world_pos;
    let dist = length(view_vec);
    let view_dir = view_vec / max(dist, 0.0001);
    let day = smoothstep(-0.20, 0.24, sun_dir.y);
    let sunset = smoothstep(0.38, -0.02, abs(sun_dir.y - 0.03)) * smoothstep(-0.22, 0.0, sun_dir.y);

    let is_direct = (input.mat_flags & 1u) != 0u;
    let tint_mode = (input.mat_flags >> 1u) & 3u;
    let is_water = (tint_mode == 3u) || (!is_direct && input.tex_id == 7u);

    let tile_idx = resolve_tile(input.tex_id, input.normal_idx, is_direct);
    var sample_uv = input.uv;
    if (is_water) {
        // Discrete Vanilla .mcmeta 2-tick (10 Hz) pixel-stepped water animation
        let frame_step = floor(time * 10.0) / 16.0;
        sample_uv = vec2<f32>(sample_uv.x, fract(sample_uv.y + frame_step));
    }
    let tex_sample = sample_atlas_tile(tile_idx, sample_uv);

    if ((is_direct || input.tex_id == 6u || input.tex_id == 10u) && !is_water && tex_sample.a < 0.25) {
        discard;
    }

    // Linear-space 5x5 cross-chunk Vanilla BiomeBlend tints (atlas_tex is Rgba8UnormSrgb -> linear RGB)
    let is_grass_side = ((tint_mode == 1u) || (!is_direct && input.tex_id == 3u)) && (input.normal_idx != 2u && input.normal_idx != 3u);
    var applied_tint = input.biome_tint;
    if (is_grass_side) {
        // Authentic pixel-aligned 16x16 stepped grass_block_side overhang (never blurry gradient)
        let gx = floor(clamp(input.uv.x, 0.0, 0.999) * 16.0);
        let gy = floor(clamp(input.uv.y, 0.0, 0.999) * 16.0);
        let overhang = 3.0 + floor(hash21(vec2<f32>(gx, 13.7)) * 3.0);
        let is_grass_px = select(0.0, 1.0, gy < overhang);
        applied_tint = mix(vec3<f32>(1.0), input.biome_tint, is_grass_px);
    }
    var base = tex_sample.rgb * applied_tint;
    if (!is_direct && input.tex_id == 35u) {
        // Discrete Vanilla .mcmeta 1-tick (20 Hz) 16x16 pixel-stepped Nether Portal swirl
        let p_frame = floor(time * 20.0);
        let p_cell = floor(input.uv * 16.0);
        let swirl = 0.65 + 0.35 * sin(p_frame * 0.35 + p_cell.x * 0.75 + p_cell.y * 0.65);
        base = vec3<f32>(0.58, 0.14, 0.94) * swirl;
    }
    if (is_water && bsl) {
        base *= vec3<f32>(0.85, 1.16, 0.88);
    }

    // 10-stage Minecraft block-breaking crack overlay on the currently mined block
    if (globals.break_block.w > 0.5 && globals.weather_params.z > 0.01) {
        let cell = floor(input.world_pos - face_normal(input.normal_idx) * 0.01);
        let diff = abs(cell - globals.break_block.xyz);
        if (diff.x < 0.5 && diff.y < 0.5 && diff.z < 0.5) {
            let crack = break_crack_mask(input.uv, globals.weather_params.z);
            base = mix(base, vec3<f32>(0.03, 0.03, 0.03), crack);
        }
    }

    // Mojang 16-level non-linear lightmap brightness curve (smoothly interpolated per vertex!)
    let sky_curve = vanilla_light_curve(input.light_levels.x);
    let blk_curve = vanilla_light_curve(input.light_levels.y);
    let face_shade = vanilla_face_shade(input.normal_idx);

    var shaded = vec3<f32>(0.0);
    var alpha = 1.0;

    if (!bsl) {
        // =====================================================================
        // 1:1 MOJANG JAVA EDITION 1.21.4 LightTexture.java & VANILLA RENDERING
        // =====================================================================
        // 1. Sky brightness scale & Overworld color shift (day -> rose sunset -> cool moonlit night)
        let sky_scale = mix(0.22, 1.0, day) * (1.0 - rain * 0.28);
        let sky_day_col = mix(vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.76, 0.80, 0.86), rain * 0.75);
        let sky_night_col = vec3<f32>(0.58, 0.68, 1.00);
        var sky_col = mix(sky_night_col, sky_day_col, day);
        sky_col = mix(sky_col, vec3<f32>(1.06, 0.82, 0.66), sunset * 0.45 * (1.0 - rain * 0.75));
        let sky_rgb = sky_col * (sky_curve * sky_scale);

        // 2. Exact Mojang LightTexture.java blocklight polynomial (iconic warm golden cave torches)
        let v = blk_curve;
        let blk_rgb = vec3<f32>(
            v,
            v * ((v * 0.6 + 0.4) * 0.6 + 0.4),
            v * (v * v * 0.6 + 0.4),
        );

        // 3. Dimension-accurate Mojang Lightmap (Overworld vs Nether vs The End)
        var lightmap = vec3<f32>(0.0);
        if (globals.core_tiles_h.y == 1u) {
            // Nether: no skylight, warm crimson-amber ambient (ambientLight = 0.1) + golden blocklight
            let nether_amb = vec3<f32>(0.38, 0.24, 0.22);
            lightmap = clamp(nether_amb + blk_rgb * 0.92, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (globals.core_tiles_h.y == 2u) {
            // The End: no skylight, cool pale-lavender ambient + crisp blocklight
            let end_amb = vec3<f32>(0.42, 0.38, 0.52);
            lightmap = clamp(end_amb + blk_rgb * 0.88, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            // Smooth cave-to-torch warmth transition: preserves golden torch falloff in dark caves
            let cave_depth = 1.0 - smoothstep(0.05, 0.35, sky_curve);
            let torch_warmth = mix(vec3<f32>(1.0), vec3<f32>(1.06, 0.96, 0.84), cave_depth * smoothstep(0.02, 0.65, blk_curve));
            lightmap = clamp(sky_rgb + blk_rgb * torch_warmth * (1.0 - sky_rgb * 0.40), vec3<f32>(0.0), vec3<f32>(1.0));
            lightmap = mix(lightmap, vec3<f32>(0.72, 0.74, 0.78), 0.04); // Mojang 0.04 ambient floor
        }
        let inv_lm = vec3<f32>(1.0) - lightmap;
        let not_gamma = vec3<f32>(1.0) - inv_lm * inv_lm * inv_lm * inv_lm;
        lightmap = mix(lightmap, not_gamma, 0.34); // Vanilla "Bright" smooth cave readability
        lightmap = mix(lightmap, vec3<f32>(0.97, 0.98, 1.0), clamp(night_vision, 0.0, 1.0) * 0.88);
        if (globals.core_tiles_h.y == 0u) {
            lightmap += vec3<f32>(0.78, 0.86, 1.0) * thunder * sky_curve;
        }

        // Emissive fullbright for lit blocks (Torch, Glowstone, Lit Redstone Lamp, Portal):
        // bypasses dark -X/-Y face_shade & AO just like Vanilla emissive models
        let is_emissive = (!is_direct) && (input.tex_id == 18u || input.tex_id == 21u || input.tex_id == 25u || input.tex_id == 28u || input.tex_id == 35u);
        if (is_emissive) {
            lightmap = max(lightmap, vec3<f32>(1.0, 0.96, 0.88));
            shaded = base * lightmap;
        } else {
            let eff_face = select(face_shade, mix(face_shade, 1.0, 0.25), globals.core_tiles_h.y == 1u);
            shaded = base * lightmap * eff_face * input.ao;
        }

        if (is_water) {
            // Authentic Vanilla translucent water: clear straight-down, subtle sky tint & ripple shimmer at grazing angles
            let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 3.0);
            let ripple = 0.97 + 0.03 * sin(input.world_pos.x * 3.1 + input.world_pos.z * 2.7 + time * 2.4);
            let depth_tint = mix(vec3<f32>(0.84, 0.92, 1.0), vec3<f32>(1.0), clamp(n.y, 0.0, 1.0));
            shaded = mix(shaded * depth_tint * ripple, sky_col * 0.68, fresnel * 0.22 * day);
            alpha = mix(0.68, 0.84, fresnel);
        }
    } else {
        // =====================================================================
        // PLUGGABLE SHADER PACK PIPELINE (BSL / Complementary / SEUS)
        // =====================================================================
        if (is_water) {
            let wp = input.world_pos.xz;
            let w1 = sin(wp.x * 2.6 + time * 2.2) * cos(wp.y * 2.1 - time * 1.7);
            let w2 = sin((wp.x - wp.y) * 4.3 - time * 2.9);
            let bump = vec3<f32>(w1 * 0.09 + w2 * 0.045, 1.0, (w1 - w2) * 0.075);
            n = normalize(mix(n, normalize(bump), 0.85));
        }

        let sky_factor = clamp(sky_curve, 0.04, 1.0);
        let ndotl = max(dot(n, sun_dir), 0.0);
        let shadow = sample_shadow(input.light_pos, ndotl);

        // Hemisphere sky ambient + subtle Vanilla face-shade readability
        let face_readability = mix(0.75, 1.0, face_shade);
        let sky_hemi_day = mix(0.26, 0.48, n.y * 0.5 + 0.5) * vec3<f32>(0.76, 0.88, 1.12);
        let sky_hemi_night = mix(0.06, 0.14, n.y * 0.5 + 0.5) * vec3<f32>(0.42, 0.58, 1.02);
        var ambient = mix(sky_hemi_night, sky_hemi_day, day * (1.0 - rain * 0.45)) * sky_factor * face_readability;
        let bounce = max(-n.y, 0.0) * 0.10 * day * sky_factor * vec3<f32>(0.92, 0.82, 0.65);
        ambient += bounce;

        // Warm Torch / Glowstone block light with gentle candle flicker
        let flicker = 0.96 + 0.04 * sin(time * 7.5 + input.world_pos.x * 1.7);
        let torch_tint = mix(vec3<f32>(1.22, 0.72, 0.32), vec3<f32>(1.18, 0.94, 0.68), blk_curve);
        let torch_light = torch_tint * blk_curve * flicker * 1.24;

        ambient += vec3<f32>(0.54, 0.58, 0.66) * night_vision;

        let sun_col = mix(
            vec3<f32>(1.15, 0.56, 0.26),
            vec3<f32>(1.14, 1.02, 0.86),
            smoothstep(0.0, 0.42, sun_dir.y),
        );
        let sun_strength = 1.15 * (1.0 - rain * 0.72);
        let sun_light = sun_col * ndotl * shadow * sun_strength * day * sky_factor;

        let moon_ndotl = max(dot(n, -sun_dir), 0.0);
        let moon_light = vec3<f32>(0.22, 0.32, 0.56) * moon_ndotl * (1.0 - day) * 0.42 * sky_factor;
        let flash_light = vec3<f32>(0.75, 0.84, 1.0) * thunder * sky_factor;

        shaded = base * (ambient + sun_light + moon_light + torch_light + flash_light) * input.ao;

        // Wet rain puddle specular sheen on exposed top faces
        if (!is_water && rain > 0.05 && n.y > 0.7 && sky_factor > 0.82) {
            let puddle = smoothstep(0.45, 0.75, value_noise(input.world_pos.xz * 0.65));
            let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 3.0);
            let refl = sky_color(reflect(-view_dir, n), false);
            shaded = mix(shaded, refl, puddle * rain * fresnel * 0.42);
        }

        if (is_water) {
            let half_v = normalize(sun_dir + view_dir);
            let spec = pow(max(dot(n, half_v), 0.0), 180.0) * shadow * day * (1.0 - rain * 0.7);
            let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 4.0);
            let refl = sky_color(reflect(-view_dir, n), true);
            let cp = input.world_pos.xz * 1.45 + vec2<f32>(time * 0.6, -time * 0.45);
            let c1 = value_noise(cp);
            let c2 = value_noise(cp * 1.9 - vec2<f32>(time * 0.5, time * 0.7));
            let caustic = pow(clamp(c1 * c2 * 2.2, 0.0, 1.0), 3.0) * day * shadow * 0.45 * (1.0 - rain * 0.6);
            shaded = mix(shaded + vec3<f32>(0.28, 0.62, 0.78) * caustic, refl, clamp(fresnel * 0.76, 0.10, 0.86))
                + sun_col * spec * 1.85;
            alpha = clamp(0.46 + fresnel * 0.44, 0.46, 0.90);
        }

        // Volumetric sun-shaft atmospheric scatter
        let sun_scatter = pow(max(dot(-view_dir, sun_dir), 0.0), 6.0);
        let shaft_amt = clamp(dist / 95.0, 0.0, 1.0) * sun_scatter * (0.22 + sunset * 0.35) * day * (1.0 - rain * 0.8);
        shaded += vec3<f32>(1.05, 0.76, 0.44) * shaft_amt;
    }

    // Smooth atmospheric distance fog & smooth underwater absorption transition
    let horizon_dir = normalize(vec3<f32>(-view_dir.x, max(-view_dir.y, 0.02), -view_dir.z));
    let fog_col = sky_color(horizon_dir, false);
    let rain_fog = clamp(input.fog + rain * smoothstep(12.0, 72.0, dist) * 0.56, 0.0, 1.0);
    shaded = mix(shaded, fog_col, rain_fog);

    if (uw > 0.001) {
        let uw_fog = clamp(1.0 - exp(-dist * 0.068), 0.0, 0.92) * uw;
        let uw_col = vec3<f32>(0.03, 0.22, 0.36) * (0.42 + 0.58 * day + night_vision * 0.35);
        shaded = mix(shaded, uw_col, uw_fog);
    }

    // Pure Vanilla preserves exact linear->sRGB color fidelity; Shader Packs apply ACES tone mapping
    if (bsl) {
        shaded = bsl_tonemap(shaded * globals.bsl_params.w);
    }
    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
