// Skybox, celestial bodies (sun/moon/stars), and 3D volumetric/vanilla clouds.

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
        // W18: Smoothly blended Nether multi-biome fog (Crimson Forest, Soul Sand Valley, Basalt Deltas, Warped Forest)
        let elev_n = clamp(abs(dir.y), 0.0, 1.0);
        let base_nether = vec3<f32>(0.20, 0.032, 0.028);
        let nether_horiz = mix(base_nether, globals.biome_fog_color.rgb, clamp(globals.biome_fog_color.w, 0.0, 1.0));
        return mix(nether_horiz, nether_horiz * 0.42, elev_n);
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
        // W41: Tile-sample real `end_sky.png` static purple-black fabric nebula texture
        let end_tex = textureSampleLevel(env_end_sky_tex, env_sampler_repeat, e_uv * 2.5, 0.0).rgb;
        // 1.21.9 The End periodic sky purple light flashes (respects Accessibility Hide Sky Flashes bit 10)
        let hide_flashes = ((globals.render_meta.y >> 10u) & 1u) != 0u;
        let flash_cycle = fract(globals.sun_dir_time.w * 0.045);
        let flash_env = smoothstep(0.92, 0.955, flash_cycle) * (1.0 - smoothstep(0.96, 1.0, flash_cycle));
        let flash_dir = normalize(vec3<f32>(0.45, 0.55, -0.70));
        let flash_beam = pow(max(dot(dir, flash_dir), 0.0), 6.0);
        let end_flash = select(vec3<f32>(0.46, 0.18, 0.68) * flash_env * (0.28 + 0.85 * flash_beam), vec3<f32>(0.0), hide_flashes);
        return base_e * 0.45 + end_tex * 0.42 + end_flash;
    }
    let pbr_mode = globals.shader_params.x > 0.5;
    let uw = clamp(globals.shader_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let sun_elev = sun_dir.y;

    // Smooth Mojang day/night & sunrise/sunset curves
    let day = smoothstep(-0.20, 0.24, sun_elev);
    let sunset = smoothstep(0.38, -0.02, abs(sun_elev - 0.03)) * smoothstep(-0.22, 0.0, sun_elev);

    let elev = clamp(dir.y, 0.0, 1.0);
    let t = pow(elev, select(0.36, 0.48, pbr_mode));

    // Exact linear-space Mojang Overworld sky (#78A7FF zenith -> #BCD6FF horizon) blended with server biome sky/fog
    let base_day_zenith = select(vec3<f32>(0.185, 0.390, 1.00), vec3<f32>(0.13, 0.40, 0.88), pbr_mode);
    let base_day_horizon = select(vec3<f32>(0.50, 0.67, 1.00), vec3<f32>(0.64, 0.84, 0.99), pbr_mode);
    let day_zenith = mix(base_day_zenith, globals.biome_sky_color.rgb, clamp(globals.biome_sky_color.w, 0.0, 1.0));
    let day_horizon = mix(base_day_horizon, globals.biome_fog_color.rgb, clamp(globals.biome_fog_color.w, 0.0, 1.0));
    let night_zenith = select(vec3<f32>(0.0012, 0.0020, 0.0075), vec3<f32>(0.012, 0.026, 0.082), pbr_mode);
    let night_horizon = select(vec3<f32>(0.0065, 0.010, 0.028), vec3<f32>(0.045, 0.075, 0.16), pbr_mode);

    let zenith = mix(night_zenith, day_zenith, day);
    let horizon = mix(night_horizon, day_horizon, day);
    let hide_sky = ((globals.render_meta.y >> 23u) & 1u) != 0u;
    let hide_sun_moon = ((globals.render_meta.y >> 24u) & 1u) != 0u;
    let hide_stars = ((globals.render_meta.y >> 25u) & 1u) != 0u;
    if (hide_sky) {
        return horizon;
    }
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
    let sunset_tint = select(vanilla_sunset_grad, vec3<f32>(1.10, 0.44, 0.18), pbr_mode);
    col = mix(col, sunset_tint, clamp(sunset_glow * 0.86, 0.0, 0.90));

    // Smooth overcast rain & darker thunder-storm sky transition
    let rain_sky = mix(vec3<f32>(0.020, 0.028, 0.048), vec3<f32>(0.18, 0.22, 0.28), day);
    let storm_dark = clamp(rain * 0.82 + thunder * 0.14, 0.0, 0.92);
    col = mix(col, rain_sky, storm_dark);

    // Sun & Moon (respects Video Settings -> Details -> Sun & Moon toggle)
    let sm_mask = select(1.0, 0.0, hide_sun_moon);
    let sun_amt = max(dot(dir, sun_dir), 0.0);
    let sun_vis = smoothstep(-0.14, -0.02, sun_elev) * (1.0 - rain * 0.88) * sm_mask;
    let moon_amt = max(dot(dir, -sun_dir), 0.0);
    let moon_vis = smoothstep(-0.14, -0.02, -sun_elev) * (1.0 - rain * 0.88) * sm_mask;

    if (pbr_mode) {
        col += vec3<f32>(1.0, 0.68, 0.36) * pow(sun_amt, 6.0) * (0.24 + sunset * 0.55) * sun_vis;
        col += vec3<f32>(1.0, 0.86, 0.62) * pow(sun_amt, 48.0) * 0.62 * sun_vis;
        col += vec3<f32>(1.15, 1.05, 0.88) * smoothstep(0.9968, 0.9991, sun_amt) * 2.10 * sun_vis;
        col += vec3<f32>(0.42, 0.56, 0.85) * pow(moon_amt, 18.0) * 0.22 * moon_vis;
        col += vec3<f32>(0.82, 0.89, 1.0) * smoothstep(0.9972, 0.9990, moon_amt) * 1.25 * moon_vis;
    } else {
        // W41: 1:1 Vanilla Sun (`sun.png`, Additive Blending so black background stays transparent)
        let sun_fwd = dot(dir, sun_dir);
        if (sun_fwd > 0.5 && sun_vis > 0.01) {
            let s_up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun_dir.y) > 0.95);
            let s_right = normalize(cross(s_up_ref, sun_dir));
            let s_up = normalize(cross(sun_dir, s_right));
            let su = (dot(dir, s_right) / sun_fwd) / 0.22;
            let sv = (dot(dir, s_up) / sun_fwd) / 0.22;
            if (abs(su) <= 1.0 && abs(sv) <= 1.0) {
                let s_uv = clamp(vec2<f32>(su * 0.5 + 0.5, 0.5 - sv * 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
                let s_tex = textureSampleLevel(env_sun_tex, env_sampler_clamp, s_uv, 0.0).rgb;
                col += s_tex * sun_vis * 1.15;
            }
        }

        // W41: 1:1 Vanilla 8-phase Moon (`moon_phases.png` 4 cols x 2 rows, Additive Blending)
        let moon_dir = -sun_dir;
        let moon_fwd = dot(dir, moon_dir);
        if (moon_fwd > 0.5 && moon_vis > 0.01) {
            let m_up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(moon_dir.y) > 0.95);
            let m_right = normalize(cross(m_up_ref, moon_dir));
            let m_up = normalize(cross(moon_dir, m_right));
            let mu = (dot(dir, m_right) / moon_fwd) / 0.14;
            let mv = (dot(dir, m_up) / moon_fwd) / 0.14;
            if (abs(mu) <= 1.0 && abs(mv) <= 1.0) {
                let phase = u32(floor(globals.weather_params.w + 0.5)) % 8u;
                let m_col = f32(phase % 4u);
                let m_row = f32(phase / 4u);
                let local_uv = clamp(vec2<f32>(mu * 0.5 + 0.5, 0.5 - mv * 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
                let cell_uv = (vec2<f32>(m_col, m_row) + local_uv) * vec2<f32>(0.25, 0.5);
                let m_tex = textureSampleLevel(env_moon_tex, env_sampler_clamp, cell_uv, 0.0).rgb;
                col += m_tex * moon_vis;
            }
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
    if (!hide_stars && include_clouds && dir.y > 0.03 && star_night > 0.02) {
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
        let star_scale = select(78.0, 92.0, pbr_mode);
        let star_pos = s_uv * star_scale;
        let star_cell = floor(star_pos) + vec2<f32>(face_seed, face_seed * 1.7);
        let star_local = fract(star_pos);
        let rnd = hash21(star_cell);
        if (rnd > 0.978) {
            // Crisp tiny Vanilla 2-3px square stars jittered inside each cell (never oversized blocks)
            let jx = 0.18 + 0.64 * hash21(star_cell + vec2<f32>(3.1, 11.7));
            let jy = 0.18 + 0.64 * hash21(star_cell + vec2<f32>(17.3, 5.9));
            let half_sz = select(0.11, 0.13, pbr_mode);
            if (abs(star_local.x - jx) < half_sz && abs(star_local.y - jy) < half_sz) {
                let base_twinkle = 0.68 + 0.32 * hash21(star_cell + vec2<f32>(7.3, 19.1));
                let twinkle = select(base_twinkle, 0.55 + 0.45 * sin(globals.sun_dir_time.w * 2.5 + rnd * 120.0), pbr_mode);
                let star_vis = star_night * smoothstep(0.03, 0.24, dir.y) * select(0.72, 0.88, pbr_mode);
                col += vec3<f32>(0.88, 0.93, 1.0) * twinkle * star_vis;
            }
        }
    }

    // W44: Lightning bolt thunder flash momentarily illuminates the storm sky
    if (thunder > 0.01) {
        col = mix(col, vec3<f32>(0.78, 0.86, 1.0), clamp(thunder * 0.62, 0.0, 0.72));
    }
    // W42: Clouds are rendered in a dedicated depth-tested pass (`cloud_fs`) using real `clouds.png`.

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
    if (globals.shader_params.x > 0.5) {
        col = filmic_tonemap(col * globals.shader_params.w);
    }
    return vec4<f32>(col, 1.0);
}

struct CloudOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

fn sample_cloud_cell(cell: vec2<i32>, dims: vec2<f32>) -> f32 {
    let uv = (vec2<f32>(cell) + vec2<f32>(0.5, 0.5)) / dims;
    return textureSampleLevel(env_clouds_tex, env_sampler_repeat, uv, 0.0).a;
}

/// W42: Depth-tested 3D Fancy / 2D Fast cloud pass driven by real `textures/environment/clouds.png`.
/// Each texel = 12x12 world blocks, slab height y = 192.0..196.0, drifting west at 0.6 blocks/sec.
@fragment
fn cloud_fs(input: SkyOut) -> CloudOut {
    if ((globals.render_meta.y & 0xFFu) != 0u) {
        discard;
    }
    let cloud_mode = (globals.render_meta.y >> 8u) & 0x3u;
    if (cloud_mode == 0u) {
        discard;
    }
    let world_h = globals.inv_view_proj * vec4<f32>(input.ndc, 1.0, 1.0);
    let world_pt = world_h.xyz / world_h.w;
    let dir = normalize(world_pt - globals.camera_pos.xyz);
    if (abs(dir.y) < 0.008) {
        discard;
    }

    let pbr_mode = globals.shader_params.x > 0.5;
    let cloud_y_bot = select(192.0, globals.fog_cloud_params.y, globals.fog_cloud_params.y > 1.0);
    let cloud_max_dist = select(900.0, clamp(globals.fog_cloud_params.w, 128.0, 2048.0), globals.fog_cloud_params.w > 1.0);
    let cloud_y_top = cloud_y_bot + 4.0;
    let cell_size = 12.0;
    // Westward drift: 0.03 blocks/tick = 0.6 blocks/sec
    let drift = vec2<f32>(globals.sun_dir_time.w * 0.6, 0.0);
    let cloud_dims = max(vec2<f32>(textureDimensions(env_clouds_tex)), vec2<f32>(1.0, 1.0));
    let cam = globals.camera_pos.xyz;

    var hit = false;
    var hit_t = 0.0;
    var face_shade = 1.0;

    if (cloud_mode == 1u) {
        // Fast (2D): flat cloud sheet at y = 192.0
        let t_flat = (cloud_y_bot - cam.y) / dir.y;
        if (t_flat > 0.0 && t_flat < cloud_max_dist) {
            let wp = cam.xz + dir.xz * t_flat + drift;
            let cell = vec2<i32>(floor(wp / cell_size));
            let a = sample_cloud_cell(cell, cloud_dims);
            let fbm_mod = select(1.0, 0.72 + 0.56 * fbm_clouds(wp * 0.012), pbr_mode);
            if (a * fbm_mod >= 0.5) {
                hit = true;
                hit_t = t_flat;
                face_shade = 0.90;
            }
        }
    } else {
        // Fancy (3D): exact 2D voxel DDA inside y = 192.0..196.0 slab
        let t0 = (cloud_y_bot - cam.y) / dir.y;
        let t1 = (cloud_y_top - cam.y) / dir.y;
        let t_enter = max(min(t0, t1), 0.0);
        let t_exit = min(max(t0, t1), cloud_max_dist);
        if (t_exit > t_enter) {
            let start_wp = cam.xz + dir.xz * (t_enter + 0.001) + drift;
            var cell = vec2<i32>(floor(start_wp / cell_size));
            // Entry face shading: top = 1.0, bottom = 0.7
            if (t_enter > 0.0) {
                face_shade = select(0.70, 1.00, dir.y < 0.0);
            } else {
                face_shade = select(1.00, 0.70, cam.y <= cloud_y_bot + 0.5);
            }
            let a0 = sample_cloud_cell(cell, cloud_dims);
            if (a0 >= 0.5) {
                hit = true;
                hit_t = t_enter;
            } else {
                let ray_xz = dir.xz;
                let step_x = select(-1, 1, ray_xz.x >= 0.0);
                let step_z = select(-1, 1, ray_xz.y >= 0.0);
                let inv_dx = select(1e30, cell_size / abs(ray_xz.x), abs(ray_xz.x) > 1e-5);
                let inv_dz = select(1e30, cell_size / abs(ray_xz.y), abs(ray_xz.y) > 1e-5);
                let next_x = select(f32(cell.x) * cell_size, f32(cell.x + 1) * cell_size, step_x > 0);
                let next_z = select(f32(cell.y) * cell_size, f32(cell.y + 1) * cell_size, step_z > 0);
                var t_max_x = t_enter + select(1e30, (next_x - start_wp.x) / ray_xz.x, abs(ray_xz.x) > 1e-5);
                var t_max_z = t_enter + select(1e30, (next_z - start_wp.y) / ray_xz.y, abs(ray_xz.y) > 1e-5);
                for (var i = 0; i < 64; i++) {
                    var step_t = 0.0;
                    if (t_max_x < t_max_z) {
                        step_t = t_max_x;
                        if (step_t > t_exit) {
                            break;
                        }
                        cell.x += step_x;
                        t_max_x += inv_dx;
                        // East/West (±X) side face
                        face_shade = 0.80;
                    } else {
                        step_t = t_max_z;
                        if (step_t > t_exit) {
                            break;
                        }
                        cell.y += step_z;
                        t_max_z += inv_dz;
                        // North/South (±Z) side face
                        face_shade = 0.90;
                    }
                    let a = sample_cloud_cell(cell, cloud_dims);
                    if (a >= 0.5) {
                        hit = true;
                        hit_t = step_t;
                        break;
                    }
                }
            }
        }
    }

    if (!hit) {
        discard;
    }

    let rain = globals.weather_params.x;
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let sun_elev = sun_dir.y;
    let day = smoothstep(-0.20, 0.24, sun_elev);
    let sunset = smoothstep(0.38, -0.02, abs(sun_elev - 0.03)) * smoothstep(-0.22, 0.0, sun_elev);
    let sun_amt = max(dot(dir, sun_dir), 0.0);
    let sun_vis = smoothstep(-0.08, 0.06, sun_elev) * (1.0 - rain * 0.88);

    let c_day = mix(vec3<f32>(0.99, 0.995, 1.0), vec3<f32>(0.40, 0.44, 0.50), rain);
    let c_night = vec3<f32>(0.015, 0.022, 0.042);
    var c_col = mix(c_night, c_day, day) * face_shade;
    c_col = mix(c_col, vec3<f32>(0.99, 0.56, 0.34) * face_shade, sunset * 0.58 * (1.0 - rain));
    let thunder_fl = globals.weather_params.y;
    if (thunder_fl > 0.01) {
        c_col = mix(c_col, vec3<f32>(0.90, 0.95, 1.0), clamp(thunder_fl * 0.75, 0.0, 0.85));
    }

    if (pbr_mode) {
        let hit_wp = cam.xz + dir.xz * hit_t + drift;
        let fbm_detail = 0.84 + 0.30 * fbm_clouds(hit_wp * 0.018);
        c_col *= fbm_detail;
        // Soft forward-scattering silver lining near the sun
        c_col += vec3<f32>(1.0, 0.90, 0.72) * pow(sun_amt, 8.0) * 0.36 * sun_vis;
        c_col = filmic_tonemap(c_col * globals.shader_params.w);
    }

    let max_alpha = select(0.88, 0.72, cloud_mode == 1u);
    let dist_fade = exp(-hit_t * (1.44 / cloud_max_dist)) * smoothstep(0.012, 0.10, abs(dir.y));
    let cloud_dens_mult = select(1.0, OPT_CLOUD_DENSITY, pbr_mode);
    let alpha = clamp(dist_fade * max_alpha * cloud_dens_mult, 0.0, 0.96);
    if (alpha <= 0.01) {
        discard;
    }

    let hit_world_pos = cam + dir * hit_t;
    let clip = globals.view_proj * vec4<f32>(hit_world_pos, 1.0);
    var out: CloudOut;
    out.color = vec4<f32>(c_col, alpha);
    out.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    return out;
}
