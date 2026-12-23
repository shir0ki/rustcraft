// RustCraft 1:1 Vanilla + Pluggable Shader Pack WGSL Shaders:
// - Pure Vanilla mode (`bsl_params.x < 0.5`):
//   * Exact Mojang directional face shading (+Y 1.0, ±Z 0.8, ±X 0.6, -Y 0.5)
//   * Exact Mojang 16-level non-linear lightmap curve (`x / (3 - 2x)`) with smooth per-vertex lighting
//   * Authentic Vanilla day -> sunrise/sunset horizon glow -> starlit night transitions
//   * Crisp square Vanilla Sun & Moon + classic flat drifting Vanilla clouds
//   * Linear-space biome grass/foliage/water tints & smooth underwater/distance fog (zero artificial tone-map washout)
// - Shader Pack mode (`bsl_params.x >= 0.5`, Warm Daylight / Crisp Daylight / Cinematic Golden / custom):
//   * 2048x2048 rotated Poisson-disk PCF soft shadows, Rayleigh/Mie sky, volumetric FBM clouds,
//     wind-waving foliage with subsurface scattering, Fresnel/caustic/moonlit water, wet rain sheen,
//     volumetric sun shafts & ACES tone mapping

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir_time: vec4<f32>,   // xyz = sun dir, w = elapsed secs
    render_meta: vec4<u32>,    // x = atlas_cols, y = dimension_id, z = steve_skin_base, w = fallback_stone_tile
    bsl_params: vec4<f32>,     // x = shader_pbr_enabled, y = night_vision, z = underwater_blend (0..1), w = exposure
    weather_params: vec4<f32>, // x = rain_strength, y = thunder_flash, z = break_progress (0..1), w = moon_phase (0..7)
    break_block: vec4<f32>,    // xyz = world coords of block being mined, w = active (0/1)
    biome_sky_color: vec4<f32>,
    biome_fog_color: vec4<f32>,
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
    @location(2) section_offset: vec4<f32>,
    @location(3) section_grass_tint: vec4<f32>,
    @location(4) section_foliage_tint: vec4<f32>,
    @location(5) section_water_tint: vec4<f32>,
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
        case 0u: { return 0.50; }
        case 1u: { return 0.68; }
        case 2u: { return 0.84; }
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
    if ((globals.render_meta.y & 0xFFu) == 1u) {
        // Authentic Minecraft Nether crimson fog atmosphere
        let elev_n = clamp(abs(dir.y), 0.0, 1.0);
        return mix(vec3<f32>(0.22, 0.035, 0.030), vec3<f32>(0.09, 0.014, 0.014), elev_n);
    }
    if ((globals.render_meta.y & 0xFFu) == 2u) {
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
        // 1.21.9 The End periodic sky purple light flashes (respects Accessibility Hide Sky Flashes bit 10)
        let hide_flashes = ((globals.render_meta.y >> 10u) & 1u) != 0u;
        let flash_cycle = fract(globals.sun_dir_time.w * 0.045);
        let flash_env = smoothstep(0.92, 0.955, flash_cycle) * (1.0 - smoothstep(0.96, 1.0, flash_cycle));
        let flash_dir = normalize(vec3<f32>(0.45, 0.55, -0.70));
        let flash_beam = pow(max(dot(dir, flash_dir), 0.0), 6.0);
        let end_flash = select(vec3<f32>(0.46, 0.18, 0.68) * flash_env * (0.28 + 0.85 * flash_beam), vec3<f32>(0.0), hide_flashes);
        return base_e + vec3<f32>(0.075, 0.042, 0.125) * nebula + end_flash;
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
    let t = pow(elev, select(0.36, 0.48, bsl));

    // Exact linear-space Mojang Overworld sky (#78A7FF zenith -> #BCD6FF horizon) blended with server biome sky/fog
    let base_day_zenith = select(vec3<f32>(0.185, 0.390, 1.00), vec3<f32>(0.13, 0.40, 0.88), bsl);
    let base_day_horizon = select(vec3<f32>(0.50, 0.67, 1.00), vec3<f32>(0.64, 0.84, 0.99), bsl);
    let day_zenith = mix(base_day_zenith, globals.biome_sky_color.rgb, clamp(globals.biome_sky_color.w, 0.0, 1.0));
    let day_horizon = mix(base_day_horizon, globals.biome_fog_color.rgb, clamp(globals.biome_fog_color.w, 0.0, 1.0));
    let night_zenith = select(vec3<f32>(0.0012, 0.0020, 0.0075), vec3<f32>(0.012, 0.026, 0.082), bsl);
    let night_horizon = select(vec3<f32>(0.0065, 0.010, 0.028), vec3<f32>(0.045, 0.075, 0.16), bsl);

    let zenith = mix(night_zenith, day_zenith, day);
    let horizon = mix(night_horizon, day_horizon, day);
    var col = mix(horizon, zenith, t);
    // 26.4 Sky Occluder & Improved Fog: smoothly blend below-horizon sky angles into horizon fog
    if (dir.y < 0.0) {
        let occ = smoothstep(0.0, -0.22, dir.y);
        let below_fog = horizon * mix(0.62, 0.88, day);
        col = mix(col, below_fog, occ);
    }

    // Directional Vanilla sunrise/sunset dual-band horizon glow fan (strongest looking toward the sun)
    let horiz_align = max(dot(normalize(vec2<f32>(dir.x, dir.z) + vec2<f32>(0.0001, 0.0)), normalize(vec2<f32>(sun_dir.x, sun_dir.z) + vec2<f32>(0.0001, 0.0))), 0.0);
    let horizon_band = pow(1.0 - elev, 3.0);
    // 1.21.11: Rain & thunderstorms smoothly attenuate sunrise/sunset horizon glow
    let sunset_glow = sunset * (0.35 + 0.65 * pow(horiz_align, 2.0)) * horizon_band * (1.0 - clamp(rain * 0.85 + thunder * 0.40, 0.0, 1.0));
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
    let star_night = smoothstep(-0.02, -0.18, sun_elev) * (1.0 - rain * 0.92);
    if (include_clouds && dir.y > 0.03 && star_night > 0.02) {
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
        let star_scale = select(78.0, 92.0, bsl);
        let star_pos = s_uv * star_scale;
        let star_cell = floor(star_pos) + vec2<f32>(face_seed, face_seed * 1.7);
        let star_local = fract(star_pos);
        let rnd = hash21(star_cell);
        if (rnd > 0.978) {
            // Crisp tiny Vanilla 2-3px square stars jittered inside each cell (never oversized blocks)
            let jx = 0.18 + 0.64 * hash21(star_cell + vec2<f32>(3.1, 11.7));
            let jy = 0.18 + 0.64 * hash21(star_cell + vec2<f32>(17.3, 5.9));
            let half_sz = select(0.11, 0.13, bsl);
            if (abs(star_local.x - jx) < half_sz && abs(star_local.y - jy) < half_sz) {
                let base_twinkle = 0.68 + 0.32 * hash21(star_cell + vec2<f32>(7.3, 19.1));
                let twinkle = select(base_twinkle, 0.55 + 0.45 * sin(globals.sun_dir_time.w * 2.5 + rnd * 120.0), bsl);
                let star_vis = star_night * smoothstep(0.03, 0.24, dir.y) * select(0.72, 0.88, bsl);
                col += vec3<f32>(0.88, 0.93, 1.0) * twinkle * star_vis;
            }
        }
    }

    // True 3D Extruded Voxel Clouds (12x4x12 block slabs at y=192..196 with real side/top/bottom faces)
    let cam_y = globals.camera_pos.y;
    let cloud_y_bot = 192.0;
    let cloud_y_top = 196.0;
    let cloud_mode = (globals.render_meta.y >> 8u) & 0x3u;
    if (include_clouds && cloud_mode != 0u && abs(dir.y) > 0.015) {
        let drift = vec2<f32>(globals.sun_dir_time.w * 0.65, 0.0);
        let thresh = mix(0.58, 0.42, rain);
        var hit = false;
        var hit_t = 0.0;
        var face_shade = select(0.78, 1.00, cam_y >= cloud_y_top);

        if (cloud_mode == 1u) {
            // Fast (2D): single flat translucent cloud plane at y=192.0
            let t_flat = (cloud_y_bot - cam_y) / dir.y;
            if (t_flat > 0.0 && t_flat < 680.0) {
                let wp = globals.camera_pos.xz + dir.xz * t_flat + drift;
                let cell = floor(wp / 12.0);
                let n = value_noise(cell * 0.24) * 0.65 + value_noise(cell * 0.11) * 0.35;
                if (n >= thresh) {
                    hit = true;
                    hit_t = t_flat;
                    face_shade = 0.94;
                }
            }
        } else {
            // Fancy (3D): extruded voxel cloud raymarch y=192..196
            let t0 = (cloud_y_bot - cam_y) / dir.y;
            let t1 = (cloud_y_top - cam_y) / dir.y;
            let t_enter = max(min(t0, t1), 0.0);
            let t_exit = max(t0, t1);
            if (t_exit > t_enter && t_enter < 680.0) {
                let steps = 14;
                let max_span = min(t_exit - t_enter, 220.0);
                let dt_step = max_span / f32(steps);
                var prev_cell = vec2<f32>(-99999.0, -99999.0);

                for (var i = 0; i <= steps; i++) {
                    let ts = t_enter + f32(i) * dt_step;
                    let wp = globals.camera_pos.xz + dir.xz * ts + drift;
                    let cell = floor(wp / 12.0);
                    let n = value_noise(cell * 0.24) * 0.65 + value_noise(cell * 0.11) * 0.35;
                    if (n >= thresh) {
                        hit = true;
                        hit_t = ts;
                        if (i > 0) {
                            let delta_c = abs(cell - prev_cell);
                            face_shade = select(0.92, 0.85, delta_c.x >= delta_c.y);
                        }
                        break;
                    }
                    prev_cell = cell;
                }
            }
        }

        if (hit) {
            let c_day = mix(vec3<f32>(0.99, 0.995, 1.0), vec3<f32>(0.40, 0.44, 0.50), rain);
            let c_night = vec3<f32>(0.012, 0.016, 0.032);
            var c_col = mix(c_night, c_day, day) * face_shade;
            c_col = mix(c_col, vec3<f32>(0.99, 0.56, 0.34) * face_shade, sunset * 0.58 * (1.0 - rain));
            if (bsl) {
                c_col += vec3<f32>(1.0, 0.88, 0.68) * pow(sun_amt, 8.0) * 0.22 * sun_vis;
            }
            let max_alpha = select(0.92, 0.72, cloud_mode == 1u);
            let dist_fade = exp(-hit_t * 0.0014) * smoothstep(0.015, 0.14, abs(dir.y));
            col = mix(col, c_col, clamp(dist_fade * max_alpha, 0.0, max_alpha));
        }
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
    let cloud_mode = (globals.render_meta.y >> 8u) & 0x3u;
    var col = sky_color(dir, cloud_mode > 0u);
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
    let sub_mode = (word0 >> 25u) & 0x0Fu;
    var p = vec3<f32>(rx + half_x, ry + half_y, rz + half_z);
    if (sub_mode == 1u) {
        // Flat 1/16 layer (redstone wire, carpet, rail, pressure plate)
        p.y += 0.0625;
    } else if (sub_mode == 2u) {
        // Thin 3/16 door leaf / wall thickness along Z (0.1875 or 0.8125 via half_z)
        p.z = rz + select(0.1875, 0.8125, half_z > 0.25);
    } else if (sub_mode == 3u) {
        // Centered 4/16 fence post: half_x/half_z select 0.375 vs 0.625 within block cell (rx, rz)
        p.x = rx + select(0.375, 0.625, half_x > 0.25);
        p.z = rz + select(0.375, 0.625, half_z > 0.25);
    } else if (sub_mode == 4u) {
        // Authentic 3D 2/16 x 10/16 x 2/16 centered Vanilla Torch column
        p.x = rx + select(0.4375, 0.5625, half_x > 0.25);
        p.y = ry + select(0.0, 0.625, half_y > 0.25);
        p.z = rz + select(0.4375, 0.5625, half_z > 0.25);
    } else if (sub_mode == 5u) {
        // 3/16 thick vertical offset (shelf bracket, trapdoor)
        p.y += 0.1875;
    } else if (sub_mode == 6u) {
        // Centered 6/16 x 9/16 x 6/16 compact block (Lantern, Flower Pot, Candle, Skull, Heavy Core)
        p.x = rx + select(0.3125, 0.6875, half_x > 0.25);
        p.y = ry + select(0.0, 0.5625, half_y > 0.25);
        p.z = rz + select(0.3125, 0.6875, half_z > 0.25);
    } else if (sub_mode == 7u) {
        // Centered 2/16 thin vertical pane along X (z in 0.4375..0.5625)
        p.z = rz + select(0.4375, 0.5625, half_z > 0.25);
    } else if (sub_mode == 8u) {
        // Centered 2/16 thin vertical pane along Z (x in 0.4375..0.5625)
        p.x = rx + select(0.4375, 0.5625, half_x > 0.25);
    } else if (sub_mode == 9u) {
        // Full-height 2/16 x 2/16 center pane post
        p.x = rx + select(0.4375, 0.5625, half_x > 0.25);
        p.z = rz + select(0.4375, 0.5625, half_z > 0.25);
    } else if (sub_mode == 10u) {
        // Thin 3/16 door leaf / wall thickness along X (0.1875 or 0.8125 via half_x)
        p.x = rx + select(0.1875, 0.8125, half_x > 0.25);
    } else if (sub_mode == 11u) {
        // 4/16 vertical offset (0.25 or 0.75 with half_y, e.g. Enchanting Table 0..0.75)
        p.y += 0.25;
    } else if (sub_mode == 12u) {
        // Fence rail top along Z (x in 0.375..0.625, y += 0.4375)
        p.x = rx + select(0.375, 0.625, half_x > 0.25);
        p.y += 0.4375;
    } else if (sub_mode == 13u) {
        // Fence rail top along X (z in 0.375..0.625, y += 0.4375)
        p.z = rz + select(0.375, 0.625, half_z > 0.25);
        p.y += 0.4375;
    } else if (sub_mode == 14u) {
        // Fence rail bottom along Z (x in 0.375..0.625, y += 0.25)
        p.x = rx + select(0.375, 0.625, half_x > 0.25);
        p.y += 0.25;
    } else if (sub_mode == 15u) {
        // Fence rail bottom along X (z in 0.375..0.625, y += 0.25)
        p.z = rz + select(0.375, 0.625, half_z > 0.25);
        p.y += 0.25;
    }
    return p;
}

@vertex
fn shadow_vs(input: VsIn) -> @builtin(position) vec4<f32> {
    let world_pos = decode_sub_local_pos(input.word0) + input.section_offset.xyz;
    return globals.light_view_proj * vec4<f32>(world_pos, 1.0);
}

fn resolve_tile(tex_id: u32, is_direct: bool) -> u32 {
    return select(globals.render_meta.w, tex_id, is_direct);
}

fn sample_atlas_tile(tile_idx: u32, uv: vec2<f32>) -> vec4<f32> {
    let cols = globals.render_meta.x;
    let col = tile_idx % cols;
    let row = tile_idx / cols;
    let base_x = i32(col * 16u);
    let base_y = i32(row * 16u);

    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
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

fn sample_shadow(light_pos: vec4<f32>, ndotl: f32, frag_xy: vec2<f32>) -> f32 {
    let proj = light_pos.xyz / light_pos.w;
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z > 1.0 || proj.z < 0.0) {
        return 1.0;
    }
    let bias = max(0.0020 * (1.0 - ndotl), 0.00048);
    let texel = 1.35 / 2048.0;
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
        sum += textureSampleCompare(shadow_map, shadow_sampler, uv + offset, proj.z - bias);
    }
    let raw_shadow = sum / 9.0;
    // Smoothly fade shadow map edges into lit terrain to avoid harsh rectangular cutoffs
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let edge_fade = smoothstep(0.0, 0.06, edge);
    return mix(1.0, raw_shadow, edge_fade);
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
    let normal_idx = (input.word0 >> 15u) & 0x07u;
    let ao_level = (input.word0 >> 18u) & 0x03u;
    let uv_idx = (input.word0 >> 20u) & 0x03u;
    let tex_id = input.word1 & 0xFFFFu;
    let mat_flags = ((input.word1 >> 16u) & 0x07u) | (((input.word1 >> 27u) & 0x0Fu) << 3u);
    let block_l = f32((input.word1 >> 19u) & 0x0Fu) / 15.0;
    let sky_l = f32((input.word1 >> 23u) & 0x0Fu) / 15.0;

    var world_pos = decode_sub_local_pos(input.word0) + input.section_offset.xyz;

    let tint_mode_v = (mat_flags >> 1u) & 3u;
    let is_foliage_v = tint_mode_v == 2u;
    let is_water_v = tint_mode_v == 3u;

    // Authentic Vanilla 14/16 (~0.875) water top surface recess + shader-pack wind/ripple
    if (is_water_v && normal_idx == 2u) {
        if (globals.bsl_params.x > 0.5) {
            let t = globals.sun_dir_time.w;
            world_pos.y += sin(t * 2.4 + world_pos.x * 1.1 + world_pos.z * 0.9) * 0.025 - 0.115;
        } else {
            world_pos.y -= 0.115;
        }
    } else if (is_foliage_v && world_pos.y < 62.6) {
        // 1.13 Update Aquatic: subtle underwater current sway on kelp & seagrass
        let t = globals.sun_dir_time.w;
        let phase = world_pos.x * 0.85 + world_pos.z * 0.72 + world_pos.y * 0.55;
        world_pos.x += sin(t * 1.65 + phase) * 0.036;
        world_pos.z += cos(t * 1.35 + phase * 1.1) * 0.028;
    } else if (globals.bsl_params.x > 0.5 && is_foliage_v) {
        let t = globals.sun_dir_time.w;
        let wind_mult = 1.0 + globals.weather_params.x * 1.35;
        let phase = world_pos.x * 0.7 + world_pos.z * 0.55 + world_pos.y * 0.3;
        world_pos.x += sin(t * 2.1 * wind_mult + phase) * 0.042 * wind_mult;
        world_pos.z += cos(t * 1.7 * wind_mult + phase * 1.2) * 0.032 * wind_mult;
    }

    let delta_cam = world_pos - globals.camera_pos.xyz;
    // Exact Mojang Cylindrical Fog — 1.21.11 Nether fixed 10..96 block fog range & End fog range
    let cyl_dist = max(length(delta_cam.xz), abs(delta_cam.y));
    let fog_start = select(select(76.0, 10.0, (globals.render_meta.y & 0xFFu) == 1u), 36.0, (globals.render_meta.y & 0xFFu) == 2u);
    let fog_end = select(select(164.0, 96.0, (globals.render_meta.y & 0xFFu) == 1u), 116.0, (globals.render_meta.y & 0xFFu) == 2u);

    var out: VsOut;
    out.clip_pos = globals.view_proj * vec4<f32>(world_pos, 1.0);
    out.tex_id = tex_id;
    out.normal_idx = normal_idx;
    let sub_mode_v = (input.word0 >> 25u) & 0x0Fu;
    var uv_out = corner_uv(uv_idx);
    if (sub_mode_v == 4u) {
        // Exact Mojang block/torch.png UVs: flame top (7..9, 6..8), stick+flame sides (7..9, 6..16)
        if (normal_idx == 2u) {
            uv_out = vec2<f32>(0.4375, 0.375) + uv_out * vec2<f32>(0.125, 0.125);
        } else {
            uv_out = vec2<f32>(0.4375, 0.375) + uv_out * vec2<f32>(0.125, 0.625);
        }
    }
    out.uv = uv_out;
    out.ao = vanilla_ao_curve(ao_level);
    out.fog = smoothstep(fog_start, fog_end, cyl_dist);
    out.world_pos = world_pos;
    out.light_pos = globals.light_view_proj * vec4<f32>(world_pos, 1.0);
    var b_tint = vec3<f32>(1.0);
    let has_server_biome = input.section_offset.w > 0.5;
    if (tint_mode_v == 1u && normal_idx != 3u) {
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
    let is_emissive = (input.mat_flags & 0x08u) != 0u;
    let is_cross_plant = (input.mat_flags & 0x10u) != 0u;
    let is_portal = (input.mat_flags & 0x20u) != 0u;
    let is_cutout = (input.mat_flags & 0x40u) != 0u;
    let is_water = tint_mode == 3u;

    let tile_idx = resolve_tile(input.tex_id, is_direct);
    var sample_uv = input.uv;
    if (is_water) {
        // Discrete Vanilla .mcmeta 2-tick (10 Hz) pixel-stepped water animation
        let frame_step = floor(time * 10.0) / 16.0;
        sample_uv = vec2<f32>(sample_uv.x, fract(sample_uv.y + frame_step));
    }
    let tex_sample = sample_atlas_tile(tile_idx, sample_uv);

    if (is_cutout && !is_water && tex_sample.a < 0.25) {
        discard;
    }

    // Linear-space 5x5 cross-chunk Vanilla BiomeBlend tints (atlas_tex is Rgba8UnormSrgb -> linear RGB)
    let is_grass_side = (tint_mode == 1u) && !is_cutout && (input.normal_idx != 2u && input.normal_idx != 3u);
    let is_grass_bottom = (tint_mode == 1u) && !is_cutout && (input.normal_idx == 3u);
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
    if (is_water && bsl) {
        base *= vec3<f32>(0.85, 1.16, 0.88);
    }

    // 10-stage Vanilla Minecraft destroy_stage_0..9.png crack overlay on the currently mined block
    if (globals.break_block.w > 0.5 && globals.weather_params.z > 0.01) {
        let cell = floor(input.world_pos - face_normal(input.normal_idx) * 0.01);
        let diff = abs(cell - globals.break_block.xyz);
        if (diff.x < 0.5 && diff.y < 0.5 && diff.z < 0.5) {
            let stage_code = u32(globals.break_block.w + 0.5);
            if (stage_code > 1u) {
                let crack_tex = sample_atlas_tile(stage_code - 2u, input.uv);
                base = mix(base, base * crack_tex.rgb * 0.30, crack_tex.a * 0.96);
            } else {
                let crack = break_crack_mask(input.uv, globals.weather_params.z);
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
    let face_shade = vanilla_face_shade(input.normal_idx);

    var shaded = vec3<f32>(0.0);
    var alpha = select(1.0, tex_sample.a, !is_cutout && !is_water && !is_portal);

    if (!bsl) {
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
        lightmap = mix(lightmap, not_gamma, 0.14); // Crisp Mojang night/cave contrast without washing out darkness
        lightmap = mix(lightmap, vec3<f32>(0.97, 0.98, 1.0), clamp(night_vision, 0.0, 1.0) * 0.88);
        if ((globals.render_meta.y & 0xFFu) == 0u) {
            lightmap += vec3<f32>(0.78, 0.86, 1.0) * thunder * sky_curve;
        }

        // Emissive fullbright & cross-plant unshaded flags come directly from BlockProps vertex bits
        if (is_emissive) {
            lightmap = max(lightmap, vec3<f32>(1.0, 0.96, 0.88));
            shaded = base * lightmap;
        } else if (is_cross_plant) {
            shaded = base * lightmap * 0.94 * mix(input.ao, 1.0, 0.45);
        } else {
            let eff_face = select(face_shade, mix(face_shade, 1.0, 0.25), (globals.render_meta.y & 0xFFu) == 1u);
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
        // PLUGGABLE SHADER PACK PIPELINE (MODERN WGSL PBR & ATMOSPHERE)
        // =====================================================================
        if (is_water) {
            let wp = input.world_pos.xz;
            let w1 = sin(wp.x * 2.5 + time * 2.1) * cos(wp.y * 2.0 - time * 1.6);
            let w2 = sin((wp.x - wp.y) * 4.1 - time * 2.8);
            let w3 = cos((wp.x * 1.7 + wp.y * 2.9) * 2.2 + time * 1.9);
            let bump = vec3<f32>(w1 * 0.085 + w2 * 0.040 + w3 * 0.025, 1.0, (w1 - w2) * 0.072 + w3 * 0.028);
            n = normalize(mix(n, normalize(bump), 0.88));
        }

        let dim_id = globals.render_meta.y & 0xFFu;
        let sky_factor = select(clamp(sky_curve, 0.012, 1.0), 0.0, dim_id != 0u);
        let ndotl = max(dot(n, sun_dir), 0.0);
        // 1.21.6+ Vibrant Visuals Pixel-Locked Shadow Snap (snaps shadow sample to 1/16 block texel grid)
        let snapped_world = floor(input.world_pos * 16.0 + 0.5) / 16.0;
        let snapped_light_pos = globals.light_view_proj * vec4<f32>(snapped_world, 1.0);
        let shadow = select(sample_shadow(snapped_light_pos, ndotl, input.clip_pos.xy), 1.0, dim_id != 0u);

        // Hemisphere sky ambient + dimension-accurate Nether/End atmosphere
        let face_readability = mix(0.75, 1.0, face_shade);
        let sky_hemi_day = mix(0.34, 0.58, n.y * 0.5 + 0.5) * vec3<f32>(0.80, 0.90, 1.08);
        let sky_hemi_night = mix(0.05, 0.13, n.y * 0.5 + 0.5) * vec3<f32>(0.42, 0.58, 1.02);
        var ambient = mix(sky_hemi_night, sky_hemi_day, day * (1.0 - rain * 0.45)) * sky_factor * face_readability;
        if (dim_id == 1u) {
            // Nether: warm crimson-amber volumetric bounce from lava seas & netherrack
            let lava_bounce = mix(0.42, 0.24, n.y * 0.5 + 0.5);
            ambient = vec3<f32>(0.54, 0.24, 0.18) * lava_bounce * face_readability;
        } else if (dim_id == 2u) {
            // The End: eerie violet-lavender void hemisphere light
            let void_hemi = mix(0.30, 0.48, n.y * 0.5 + 0.5);
            ambient = vec3<f32>(0.40, 0.34, 0.56) * void_hemi * face_readability;
        } else {
            // Subtle moody cave ambient floor so unlit deep caves feel genuinely atmospheric
            ambient += vec3<f32>(0.012, 0.014, 0.020) * (1.0 - sky_factor);
        }
        let bounce = max(-n.y, 0.0) * 0.10 * day * sky_factor * vec3<f32>(0.92, 0.82, 0.65);
        // 1.21.6+ Vibrant Visuals Animated Underwater Caustics on sunlit submerged terrain
        var caustics = vec3<f32>(0.0);
        if (!is_water && dim_id == 0u && input.world_pos.y < 62.6 && sky_factor > 0.35 && day > 0.15) {
            let cp = input.world_pos.xz * 1.85;
            let c1 = sin(cp.x + time * 1.8 + sin(cp.y * 0.9 - time * 1.2));
            let c2 = cos(cp.y * 1.1 - time * 1.5 + cos(cp.x * 0.8 + time * 1.4));
            let caustic_val = pow(clamp((c1 * c2) * 0.5 + 0.5, 0.0, 1.0), 3.0);
            caustics = vec3<f32>(0.18, 0.30, 0.36) * caustic_val * day * sky_factor * shadow * max(n.y, 0.2);
        }
        ambient += caustics;
        ambient += bounce;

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
        let sun_light = sun_col * ndotl * shadow * sun_strength * day * sky_factor;

        // Back-lit subsurface scattering on foliage/grass when looking toward the sun
        let is_foliage_sss = !is_water && (input.flags == 2u || input.flags == 3u || input.flags == 6u);
        var sss_light = vec3<f32>(0.0);
        if (is_foliage_sss) {
            let back_scatter = pow(max(dot(-view_dir, sun_dir), 0.0), 3.0);
            sss_light = sun_col * vec3<f32>(0.42, 0.56, 0.24) * back_scatter * (0.35 + 0.65 * shadow) * day * sky_factor * (1.0 - rain * 0.7);
        }

        let moon_ndotl = max(dot(n, -sun_dir), 0.0);
        let moon_light = vec3<f32>(0.22, 0.32, 0.56) * moon_ndotl * (1.0 - day) * 0.42 * sky_factor;
        let hide_sky_flashes = ((globals.render_meta.y >> 10u) & 1u) != 0u;
        let flash_light = select(vec3<f32>(0.75, 0.84, 1.0) * thunder * sky_factor, vec3<f32>(0.0), hide_sky_flashes);

        // Emissive blocks (torches, glowstone, lava, sea lanterns) radiate HDR energy into the Karis Bloom pass
        let emissive_glow = select(vec3<f32>(0.0), base * vec3<f32>(1.35, 1.24, 1.08), is_emissive);
        shaded = base * (ambient + sun_light + sss_light + moon_light + torch_light + flash_light) * input.ao + emissive_glow;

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
            let moon_half = normalize(-sun_dir + view_dir);
            let moon_spec = pow(max(dot(n, moon_half), 0.0), 96.0) * (1.0 - day) * (1.0 - rain * 0.75) * 0.42;
            let fresnel = pow(1.0 - max(dot(n, view_dir), 0.0), 4.0);
            let refl = sky_color(reflect(-view_dir, n), true);
            let cp = input.world_pos.xz * 1.45 + vec2<f32>(time * 0.6, -time * 0.45);
            let c1 = value_noise(cp);
            let c2 = value_noise(cp * 1.9 - vec2<f32>(time * 0.5, time * 0.7));
            let caustic = pow(clamp(c1 * c2 * 2.2, 0.0, 1.0), 3.0) * day * shadow * 0.45 * (1.0 - rain * 0.6);
            let aqua_body = mix(shaded, vec3<f32>(0.10, 0.44, 0.66) * (0.35 + 0.65 * day), 0.42);
            shaded = mix(aqua_body + vec3<f32>(0.30, 0.68, 0.84) * caustic, refl, clamp(fresnel * 0.56, 0.08, 0.72))
                + sun_col * spec * 1.65
                + vec3<f32>(0.55, 0.70, 0.98) * moon_spec;
            alpha = clamp(0.56 + fresnel * 0.36, 0.56, 0.90);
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
        let uw_fog = clamp(1.0 - exp(-dist * 0.072), 0.0, 0.94) * uw;
        let uw_base = mix(vec3<f32>(0.024, 0.175, 0.44), globals.biome_fog_color.rgb * vec3<f32>(0.18, 0.42, 0.65), 0.25);
        let uw_col = uw_base * (0.36 + 0.64 * day + night_vision * 0.35);
        shaded = mix(shaded, uw_col, uw_fog);
    }

    if (is_portal) {
        alpha = 0.78;
    }
    // Pure Vanilla preserves exact linear->sRGB color fidelity; Shader Packs apply ACES tone mapping
    if (bsl) {
        shaded = bsl_tonemap(shaded * globals.bsl_params.w);
    }
    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
