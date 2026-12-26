// 3D entities, block entities, particles, weather curtain, world border & target wireframe.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir_time: vec4<f32>,
    render_meta: vec4<u32>,
    shader_params: vec4<f32>,
    weather_params: vec4<f32>,
    break_block: vec4<f32>,
    biome_sky_color: vec4<f32>,
    biome_fog_color: vec4<f32>,
    biome_water_fog_color: vec4<f32>,
    fog_cloud_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(0) @binding(1)
var shadow_map: texture_depth_2d_array;

@group(0) @binding(2)
var shadow_sampler: sampler_comparison;

@group(0) @binding(3)
var atlas_tex: texture_2d<f32>;

@group(0) @binding(4)
var entity_atlas_tex: texture_2d<f32>;

@group(0) @binding(9)
var env_rain_tex: texture_2d<f32>;

@group(0) @binding(10)
var env_snow_tex: texture_2d<f32>;

@group(0) @binding(11)
var env_forcefield_tex: texture_2d<f32>;

@group(0) @binding(13)
var env_sampler_repeat: sampler;


struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn line_vs(input: LineIn) -> LineOut {
    var out: LineOut;
    var clip = globals.view_proj * vec4<f32>(input.pos, 1.0);
    // Tiny depth bias pulls wireframes slightly toward camera (zero Z-fighting)
    clip.z -= 0.00035 * clip.w;
    out.clip_pos = clip;
    out.color = input.color;
    return out;
}

@fragment
fn line_fs(input: LineOut) -> @location(0) vec4<f32> {
    return input.color;
}

struct EntityIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) tex_mode: u32,
    @location(5) tex_id: u32,
};

struct EntityOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) tex_mode: u32,
    @location(5) @interpolate(flat) tex_id: u32,
};

@vertex
fn entity_vs(input: EntityIn) -> EntityOut {
    var out: EntityOut;
    let base_mode = input.tex_mode & 0x0Fu;
    var world_pos = input.pos;
    if (base_mode == 11u) {
        // F21 (v101): Inverted-hull glowing outline extrusion scaled smoothly by camera distance.
        let cam_dist = length(world_pos - globals.camera_pos.xyz);
        let outline_width = clamp(0.018 + cam_dist * 0.0022, 0.018, 0.14);
        let n_len = length(input.normal);
        let extrude_dir = select(vec3<f32>(0.0, 1.0, 0.0), input.normal / max(n_len, 0.0001), n_len > 0.0001);
        world_pos = world_pos + extrude_dir * outline_width;
    }
    var clip = globals.view_proj * vec4<f32>(world_pos, 1.0);
    if (base_mode == 11u) {
        // Push outline slightly behind entity front faces to avoid any Z-fighting on silhouette edges.
        clip.z += 0.00008 * clip.w;
    } else {
        // Tiny depth bias for emissive overlay layers (e.g. *_eyes.png) to eliminate Z-fighting
        let is_emissive_overlay = (base_mode == 5u) || ((input.tex_mode & 0x20u) != 0u);
        if (is_emissive_overlay) {
            clip.z -= 0.00015 * clip.w;
        }
    }
    out.clip_pos = clip;
    out.normal = input.normal;
    out.color = input.color;
    out.world_pos = world_pos;
    out.uv = input.uv;
    out.tex_mode = input.tex_mode;
    out.tex_id = input.tex_id;
    return out;
}


struct ParticleQuadIn {
    @location(0) corner: vec2<f32>,
};

struct ParticleInstanceIn {
    @location(1) pos_half: vec4<f32>,
    @location(2) color_roll: vec4<f32>,
    @location(3) uv_rect: vec4<f32>,
    @location(4) tex_mode: u32,
    @location(5) tex_id: u32,
};

/// R67: GPU-instanced camera-facing particle billboard vertex shader (1 shared 4-vertex quad).
@vertex
fn particle_vs(quad: ParticleQuadIn, inst: ParticleInstanceIn) -> EntityOut {
    var out: EntityOut;
    // Extract camera right & up axes directly from view_proj basis rows (zero extra uniform).
    let cam_right = normalize(vec3<f32>(globals.view_proj[0][0], globals.view_proj[1][0], globals.view_proj[2][0]));
    let cam_up = normalize(vec3<f32>(globals.view_proj[0][1], globals.view_proj[1][1], globals.view_proj[2][1]));
    let roll = inst.color_roll.w;
    let sr = sin(roll);
    let cr = cos(roll);
    let half = inst.pos_half.w;
    let r = (cam_right * cr + cam_up * sr) * half;
    let u = (-cam_right * sr + cam_up * cr) * half;
    let world_pos = inst.pos_half.xyz + r * quad.corner.x + u * quad.corner.y;
    out.clip_pos = globals.view_proj * vec4<f32>(world_pos, 1.0);
    out.normal = normalize(cross(cam_up, cam_right));
    out.color = inst.color_roll.rgb;
    out.world_pos = world_pos;
    let u_t = quad.corner.x * 0.5 + 0.5;
    let v_t = 0.5 - quad.corner.y * 0.5;
    out.uv = vec2<f32>(
        mix(inst.uv_rect.x, inst.uv_rect.z, u_t),
        mix(inst.uv_rect.y, inst.uv_rect.w, v_t),
    );
    out.tex_mode = inst.tex_mode;
    out.tex_id = inst.tex_id;
    return out;
}

/// Depth-only entity shadow map caster (reuses EntityVertex + light_view_proj; skips contact decals).
@vertex
fn entity_shadow_vs(input: EntityIn) -> @builtin(position) vec4<f32> {
    let base_mode = input.tex_mode & 0x0Fu;
    if (base_mode == 6u || base_mode == 11u) {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    return globals.light_view_proj * vec4<f32>(input.pos, 1.0);
}

/// W78: Lightweight dynamic-entity & particle mask fragment shader for anti-ghosting TAA/TSR.
@fragment
fn dynamic_mask_fs(input: EntityOut) -> @location(0) vec4<f32> {
    if ((input.tex_mode & 0x0Fu) == 6u) {
        discard;
    }
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}

/// Exact Mojang 16-level lightmap brightness curve (`DimensionType::getBrightness`), 1:1 with `shader.wgsl`.
fn entity_vanilla_light_curve(level01: f32) -> f32 {
    let x = clamp(level01, 0.0, 1.0);
    return x / (3.0 - 2.0 * x);
}

/// 4-tap PCF shadow visibility lookup for entities in shader-pack mode.
fn sample_entity_shadow(world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    let lp = globals.light_view_proj * vec4<f32>(world_pos + n * 0.05, 1.0);
    let ndc = lp.xyz / max(lp.w, 0.0001);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let in_bounds = uv.x >= 0.002 && uv.x <= 0.998 && uv.y >= 0.002 && uv.y <= 0.998 && ndc.z >= 0.0 && ndc.z <= 1.0;
    let clamped_uv = clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998));
    let cmp_z = clamp(ndc.z - 0.0018, 0.0, 1.0);
    let texel = 1.0 / 2048.0;
    var s = 0.0;
    s += textureSampleCompareLevel(shadow_map, shadow_sampler, clamped_uv + vec2<f32>(-texel, -texel), 0, cmp_z);
    s += textureSampleCompareLevel(shadow_map, shadow_sampler, clamped_uv + vec2<f32>( texel, -texel), 0, cmp_z);
    s += textureSampleCompareLevel(shadow_map, shadow_sampler, clamped_uv + vec2<f32>(-texel,  texel), 0, cmp_z);
    s += textureSampleCompareLevel(shadow_map, shadow_sampler, clamped_uv + vec2<f32>( texel,  texel), 0, cmp_z);
    return select(1.0, s * 0.25, in_bounds);
}

fn entity_hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

/// Mojang 64x64 pixel-grid entity & player skin UV evaluator (head/face/torso/sleeves/legs/mobs).
fn sample_entity_skin_64(arch: u32, uv: vec2<f32>) -> vec4<f32> {
    let px = clamp(i32(floor(uv.x * 64.0)), 0, 63);
    let py = clamp(i32(floor(uv.y * 64.0)), 0, 63);
    let grain = 0.94 + 0.12 * entity_hash21(vec2<f32>(f32(px), f32(py)));

    // 15 = Creeper: iconic mottled leaf-green noise + black square eyes & frown on face (8..16, 8..16)
    if (arch == 15u) {
        let n = entity_hash21(vec2<f32>(f32(px), f32(py) + 7.0));
        var col = mix(vec3<f32>(0.10, 0.44, 0.08), vec3<f32>(0.36, 0.78, 0.30), n);
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            let l_eye = (fx == 1 || fx == 2) && (fy == 2 || fy == 3);
            let r_eye = (fx == 5 || fx == 6) && (fy == 2 || fy == 3);
            let nose = (fx == 3 || fx == 4) && (fy == 4 || fy == 5);
            let mouth = ((fx == 2 || fx == 5) && (fy == 5 || fy == 6 || fy == 7))
                || ((fx == 3 || fx == 4) && (fy == 5 || fy == 6));
            if (l_eye || r_eye || nose || mouth) {
                col = vec3<f32>(0.04, 0.06, 0.04);
            }
        }
        return vec4<f32>(col, 0.0);
    }

    // 14 = Skeleton: bleached skull + eye sockets/teeth + ribcage torso
    if (arch == 14u) {
        var col = vec3<f32>(0.84, 0.84, 0.80) * grain;
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            if (((fx == 1 || fx == 2 || fx == 5 || fx == 6) && fy == 4)
                || ((fx == 3 || fx == 4) && fy == 5)
                || (fx >= 1 && fx <= 6 && fy == 6)) {
                col = vec3<f32>(0.14, 0.14, 0.16);
            }
        } else if (px >= 20 && px < 28 && py >= 20 && py < 32) {
            let ty = py - 20;
            if (ty % 3 == 1 && (px != 23 && px != 24)) {
                col = vec3<f32>(0.38, 0.38, 0.36);
            }
        }
        return vec4<f32>(col, 0.0);
    }

    // 13 = Zombie: mottled olive skin + hollow dark eyes + tattered teal tunic + indigo pants
    if (arch == 13u) {
        let skin = vec3<f32>(0.32, 0.56, 0.25) * grain;
        let shirt = vec3<f32>(0.12, 0.52, 0.56) * grain;
        let pants = vec3<f32>(0.20, 0.22, 0.48) * grain;
        var col = skin;
        if (py < 16) {
            if (px >= 8 && px < 16 && py >= 8) {
                let fx = px - 8;
                let fy = py - 8;
                if ((fx == 1 || fx == 2 || fx == 5 || fx == 6) && fy == 4) {
                    col = vec3<f32>(0.06, 0.10, 0.06);
                } else if (fx >= 2 && fx <= 5 && fy == 6) {
                    col = vec3<f32>(0.20, 0.36, 0.16);
                }
            }
        } else if (px >= 16 && px < 40 && py < 32) {
            col = shirt;
        } else if (px >= 40 && py < 24) {
            col = shirt;
        } else if (px < 16 && py >= 16 && py < 32) {
            col = select(pants, vec3<f32>(0.24, 0.24, 0.26) * grain, py >= 30);
        }
        return vec4<f32>(col, 0.0);
    }

    // 10 = Pig, 11 = Cow, 12 = Sheep, 16 = Chicken, 17 = Spider, 18 = Villager
    if (arch == 10u) {
        var col = vec3<f32>(0.94, 0.62, 0.64) * grain;
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            if ((fx == 0 || fx == 7) && fy == 4) { col = vec3<f32>(0.08, 0.08, 0.08); }
            if ((fx == 1 || fx == 6) && fy == 4) { col = vec3<f32>(0.96, 0.96, 0.96); }
            if ((fx == 2 || fx == 5) && fy == 5) { col = vec3<f32>(0.42, 0.20, 0.22); }
        }
        return vec4<f32>(col, 0.0);
    }
    if (arch == 11u) {
        let spot = entity_hash21(vec2<f32>(floor(f32(px) * 0.35), floor(f32(py) * 0.35)));
        var col = select(vec3<f32>(0.30, 0.21, 0.15), vec3<f32>(0.84, 0.82, 0.78), spot > 0.66) * grain;
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            if ((fx == 1 || fx == 6) && fy == 4) { col = vec3<f32>(0.06, 0.06, 0.06); }
            if (fx >= 2 && fx <= 5 && fy >= 5 && fy <= 7) { col = vec3<f32>(0.68, 0.62, 0.60) * grain; }
        }
        return vec4<f32>(col, 0.0);
    }
    if (arch == 12u) {
        var col = vec3<f32>(0.93, 0.92, 0.89) * grain;
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            col = vec3<f32>(0.82, 0.69, 0.58) * grain;
            if ((fx == 1 || fx == 6) && fy == 3) { col = vec3<f32>(0.08, 0.08, 0.08); }
            if ((fx == 3 || fx == 4) && fy == 6) { col = vec3<f32>(0.88, 0.58, 0.58); }
        }
        return vec4<f32>(col, 0.0);
    }
    if (arch == 17u) {
        var col = vec3<f32>(0.15, 0.14, 0.17) * grain;
        var emissive = 0.0;
        if (px >= 8 && px < 16 && py >= 8 && py < 16) {
            let fx = px - 8;
            let fy = py - 8;
            if ((fx == 1 || fx == 2 || fx == 5 || fx == 6) && fy == 4) {
                col = vec3<f32>(0.98, 0.12, 0.12);
                emissive = 1.0;
            }
        }
        return vec4<f32>(col, emissive);
    }
    if (arch == 18u) {
        var col = vec3<f32>(0.46, 0.30, 0.18) * grain;
        if (py < 16) {
            col = vec3<f32>(0.82, 0.62, 0.46) * grain;
            if (px >= 8 && px < 16 && py >= 8) {
                let fx = px - 8;
                let fy = py - 8;
                if (fx >= 1 && fx <= 6 && fy == 3) { col = vec3<f32>(0.24, 0.16, 0.10); }
                if ((fx == 2 || fx == 5) && fy == 4) { col = vec3<f32>(0.12, 0.58, 0.22); }
                if ((fx == 1 || fx == 6) && fy == 4) { col = vec3<f32>(0.95, 0.95, 0.95); }
            }
        } else if (py >= 26 && py < 28) {
            col = vec3<f32>(0.22, 0.14, 0.08);
        }
        return vec4<f32>(col, 0.0);
    }

    // Default 0 / 1 = Classic Steve / Alex 64x64 Player Skin Layout
    let is_alex = arch == 1u;
    let skin = select(vec3<f32>(0.68, 0.46, 0.34), vec3<f32>(0.88, 0.70, 0.56), is_alex) * grain;
    let hair = select(vec3<f32>(0.20, 0.13, 0.06), vec3<f32>(0.76, 0.40, 0.16), is_alex) * grain;
    let shirt = select(vec3<f32>(0.02, 0.64, 0.64), vec3<f32>(0.38, 0.62, 0.26), is_alex) * grain;
    let pants = select(vec3<f32>(0.26, 0.22, 0.62), vec3<f32>(0.34, 0.26, 0.18), is_alex) * grain;
    let shoe = vec3<f32>(0.34, 0.34, 0.36) * grain;

    var col = skin;
    if (py < 16) {
        // Head region (0..32, 0..16): hair top & back, Steve/Alex face at (8..16, 8..16)
        col = hair;
        if (px >= 8 && px < 16 && py >= 8) {
            let fx = px - 8;
            let fy = py - 8;
            if (fy >= 2) { col = skin; }
            if (fy == 2 && (fx == 0 || fx == 7)) { col = hair; }
            if ((fx == 1 || fx == 6) && fy == 4) { col = vec3<f32>(0.96, 0.96, 0.98); }
            if ((fx == 2 || fx == 5) && fy == 4) { col = select(vec3<f32>(0.24, 0.22, 0.66), vec3<f32>(0.18, 0.56, 0.24), is_alex); }
            if ((fx == 3 || fx == 4) && fy == 5) { col = skin * 0.84; }
            if (!is_alex && ((fx >= 2 && fx <= 5 && fy == 7) || ((fx == 2 || fx == 5) && fy == 6))) {
                col = vec3<f32>(0.26, 0.16, 0.10);
            } else if ((fx == 3 || fx == 4) && fy == 6) {
                col = vec3<f32>(0.58, 0.36, 0.30);
            }
        } else if (py >= 11 && (px < 8 || (px >= 16 && px < 24))) {
            col = skin;
        }
    } else if (px >= 16 && px < 40 && py < 32) {
        // Torso (16..40, 16..32) with V-neck collar at front (20..28, 20..32)
        col = shirt;
        if (px >= 22 && px < 26 && py >= 20 && py < 22) {
            col = skin;
        }
    } else if (px >= 40 && py < 32) {
        // Right Arm (40..56, 16..32): sleeve on top 4px, bare skin forearm below
        col = select(skin, shirt, py < 24);
    } else if (px < 16 && py >= 16 && py < 32) {
        // Right Leg (0..16, 16..32): jeans + grey shoes at bottom 2px
        col = select(pants, shoe, py >= 30);
    } else if (py >= 48) {
        // Left Leg (16..32, 48..64) & Left Arm (32..48, 48..64)
        if (px < 32) {
            col = select(pants, shoe, py >= 62);
        } else {
            col = select(skin, shirt, py < 56);
        }
    }
    return vec4<f32>(col, 0.0);
}

@fragment
fn entity_fs(input: EntityOut) -> @location(0) vec4<f32> {
    let pbr_mode = globals.shader_params.x > 0.5;
    let night_vision = globals.shader_params.y;
    let uw = clamp(globals.shader_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let day = smoothstep(-0.18, 0.25, sun_dir.y);
    let n = normalize(input.normal);
    let dim = globals.render_meta.y & 0xFFu;

    let base_mode = input.tex_mode & 0x0Fu;
    // F21 (v101): Lightweight unlit glowing silhouette outline tinted by scoreboard team color (0x40).
    if (base_mode == 11u) {
        let pulse = 0.92 + 0.08 * sin(globals.sun_dir_time.w * 3.5);
        let outline_lin = pow(max(input.color, vec3<f32>(0.0)), vec3<f32>(2.2)) * pulse;
        return vec4<f32>(outline_lin, 1.0);
    }
    let enchanted = (input.tex_mode & 0x10u) != 0u;
    let emissive_flag = (input.tex_mode & 0x20u) != 0u;
    var base_col = input.color;
    var emissive = select(0.0, 1.0, emissive_flag);
    var out_alpha = select(1.0, 0.34, base_mode == 0u && (input.tex_mode & 0x80u) != 0u);
    if (base_mode == 1u) {
        // Real 16x16 Vanilla Atlas Tile (first-person held blocks & alpha-cutout 3D tools/items)
        let cols = globals.render_meta.x;
        let col = input.tex_id % cols;
        let row = input.tex_id / cols;
        let px = min(u32(clamp(input.uv.x, 0.0, 0.999) * 16.0), 15u);
        let py = min(u32(clamp(input.uv.y, 0.0, 0.999) * 16.0), 15u);
        let texel = textureLoad(atlas_tex, vec2<i32>(i32(col * 16u + px), i32(row * 16u + py)), 0);
        if (texel.a < 0.15) {
            discard;
        }
        base_col = texel.rgb * input.color;
        if ((input.tex_mode & 0x80u) != 0u) {
            out_alpha = texel.a;
        }
    } else if (base_mode == 2u) {
        // 64x64 Mojang UV Entity / Player Skin sheet
        if (input.tex_id == 0u && globals.render_meta.z > 0u) {
            // Bit-exact official Mojang 64x64 `steve.png` packed as 4x4 16x16 sRGB tiles in atlas_tex
            let cols = globals.render_meta.x;
            let sx = clamp(u32(floor(input.uv.x * 64.0)), 0u, 63u);
            let sy = clamp(u32(floor(input.uv.y * 64.0)), 0u, 63u);
            let t_idx = globals.render_meta.z + (sy / 16u) * 4u + (sx / 16u);
            let col = t_idx % cols;
            let row = t_idx / cols;
            let texel = textureLoad(atlas_tex, vec2<i32>(i32(col * 16u + (sx % 16u)), i32(row * 16u + (sy % 16u))), 0);
            base_col = texel.rgb * input.color;
        } else {
            let skin_s = sample_entity_skin_64(input.tex_id, input.uv);
            let skin_lin = pow(max(skin_s.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
            base_col = skin_lin * input.color;
            emissive = skin_s.a;
        }
    } else if (base_mode == 3u || base_mode == 5u || base_mode == 7u) {
        // W21/W28: Pixel-exact Nearest sampling from packed 2048x2048 EntityTextureAtlas (`@binding(4)`)
        // mode 3 = standard cutout/translucent; mode 5 = `*_eyes.png` / Blaze fullbright emissive;
        // mode 7 = Charged Creeper scrolling electric arc energy swirl (`creeper_armor.png`)
        let dims = textureDimensions(entity_atlas_tex);
        let px = clamp(i32(floor(input.uv.x * f32(dims.x))), 0, i32(dims.x) - 1);
        let py = clamp(i32(floor(input.uv.y * f32(dims.y))), 0, i32(dims.y) - 1);
        let texel = textureLoad(entity_atlas_tex, vec2<i32>(px, py), 0);
        if (base_mode == 7u) {
            let t = globals.sun_dir_time.w;
            let is_wind = (input.tex_mode & 0x80u) != 0u;
            let arc1 = sin((input.world_pos.x * 8.5 + input.world_pos.y * 6.5 - t * 4.8));
            let arc2 = sin((input.world_pos.z * 9.5 - input.world_pos.y * 7.5 + t * 3.9));
            let wave = pow(clamp(0.5 + 0.5 * (arc1 * 0.55 + arc2 * 0.45), 0.0, 1.0), 1.8);
            let luma = dot(texel.rgb, vec3<f32>(0.299, 0.587, 0.114));
            if (is_wind) {
                // W29: Breeze swirling translucent wind vortex rings (`breeze_wind.png`)
                if (texel.a < 0.08) {
                    discard;
                }
                let wind_shimmer = 0.78 + 0.22 * wave;
                base_col = mix(texel.rgb, vec3<f32>(0.88, 0.96, 1.0), 0.28) * input.color * wind_shimmer;
                out_alpha = clamp(texel.a * (0.52 + 0.24 * wave), 0.0, 0.74);
                emissive = 0.75;
            } else {
                let energy = clamp(luma * (0.55 + 0.85 * wave), 0.0, 1.0);
                if (texel.a < 0.08 || energy < 0.06) {
                    discard;
                }
                base_col = mix(vec3<f32>(0.36, 0.72, 1.0), vec3<f32>(0.85, 0.96, 1.0), wave) * input.color * (0.75 + 0.65 * energy);
                out_alpha = clamp(energy * 0.82, 0.0, 0.76);
                emissive = 1.0;
            }
        } else {
            if (texel.a < 0.1) {
                discard;
            }
            let aux_flag = (input.tex_mode & 0x80u) != 0u;
            if (base_mode == 5u) {
                // Discard dark background pixels on opaque-black `*_eyes.png` textures while keeping glowing eyes crisp
                let eye_luma = dot(texel.rgb, vec3<f32>(0.299, 0.587, 0.114));
                if (eye_luma < 0.035) {
                    discard;
                }
                // W29: Bit 0x80u on mode 5 = Warden cosine heartbeat / bioluminescent spot pulse
                let pulse = select(1.0, 0.32 + 0.68 * (0.5 + 0.5 * cos(globals.sun_dir_time.w * 4.2)), aux_flag);
                base_col = texel.rgb * input.color * pulse;
                out_alpha = texel.a * select(1.0, 0.45 + 0.55 * pulse, aux_flag);
                emissive = 1.0;
            } else {
                if (emissive_flag) {
                    emissive = 1.0;
                }
                base_col = texel.rgb * input.color;
                // Bit 0x80u on mode 3: translucent gel / wings AND W50 soft smoke/explosion/gust puffs
                // Fade alpha smoothly near horizontal block floor planes to eliminate hard clipping seams.
                let floor_fade = select(1.0, smoothstep(0.0, 0.22, fract(input.world_pos.y + 0.001)), aux_flag);
                out_alpha = select(texel.a, min(texel.a, 0.72) * floor_fade, aux_flag);
            }
        }
    } else if (base_mode == 4u) {
        // 64x64 Mojang Player Second Layer (Hat 32..64,0..16 & Jacket 16..40,32..48) with alpha cutout
        if (input.tex_id == 0u && globals.render_meta.z > 0u) {
            let cols = globals.render_meta.x;
            let sx = clamp(u32(floor(input.uv.x * 64.0)), 0u, 63u);
            let sy = clamp(u32(floor(input.uv.y * 64.0)), 0u, 63u);
            let t_idx = globals.render_meta.z + (sy / 16u) * 4u + (sx / 16u);
            let col = t_idx % cols;
            let row = t_idx / cols;
            let texel = textureLoad(atlas_tex, vec2<i32>(i32(col * 16u + (sx % 16u)), i32(row * 16u + (sy % 16u))), 0);
            if (texel.a < 0.25) {
                discard;
            }
            base_col = texel.rgb * input.color;
        } else {
        let px = clamp(i32(floor(input.uv.x * 64.0)), 0, 63);
        let py = clamp(i32(floor(input.uv.y * 64.0)), 0, 63);
        let is_alex = input.tex_id == 1u;
        var keep = false;
        var ov_col = vec3<f32>(0.24, 0.15, 0.08);
        if (px >= 32 && py < 16) {
            // Hat / outer hair tuft rim along top 3 rows + sideburns
            let ly = py % 8;
            if (py < 8 || ly < 2 || (ly == 2 && (px % 8 == 0 || px % 8 == 7))) {
                keep = true;
                ov_col = select(vec3<f32>(0.20, 0.12, 0.06), vec3<f32>(0.80, 0.44, 0.18), is_alex);
            }
        } else if (px >= 16 && px < 40 && py >= 32 && py < 48) {
            // Jacket / tunic hem & belt trim
            let jy = py - 32;
            if (jy == 10 || jy == 11 || (px >= 20 && px < 28 && (px == 20 || px == 27))) {
                keep = true;
                ov_col = select(vec3<f32>(0.08, 0.46, 0.54), vec3<f32>(0.28, 0.48, 0.18), is_alex);
            }
        }
        if (!keep) {
            discard;
        }
        base_col = pow(max(ov_col, vec3<f32>(0.0)), vec3<f32>(2.2)) * input.color;
        }
    }

    // W22: Pure Vanilla circular contact shadow decal (`base_mode == 6u`, radial falloff matching shadow.png)
    if (base_mode == 6u) {
        let d = length(input.uv * 2.0 - vec2<f32>(1.0));
        if (d >= 1.0) {
            discard;
        }
        let falloff = pow(clamp(1.0 - d * d, 0.0, 1.0), 1.35);
        let shadow_alpha = clamp(input.color.x * falloff, 0.0, 0.65);
        if (shadow_alpha < 0.01) {
            discard;
        }
        return vec4<f32>(0.02, 0.02, 0.03, shadow_alpha);
    }

    // W43: Vanilla `rain.png` (mode 8) & `snow.png` (mode 9) roof-clamped precipitation curtains
    if (base_mode == 8u || base_mode == 9u) {
        let t = globals.sun_dir_time.w;
        let rain_str = clamp(globals.weather_params.x, 0.0, 1.0);
        if (rain_str < 0.02) {
            discard;
        }
        let col_cell = floor(input.world_pos.xz);
        let col_hash = fract(sin(dot(col_cell, vec2<f32>(127.1, 311.7))) * 43758.5453);
        let col_light = clamp(input.color.x, 0.08, 1.0);
        let sun_elev = normalize(globals.sun_dir_time.xyz).y;
        let day = smoothstep(-0.20, 0.24, sun_elev);
        let amb = mix(0.24, 1.0, day) * col_light;
        if (base_mode == 8u) {
            // Fast vertical downward scrolling UV for rain streaks
            let v_scroll = input.uv.y + t * 2.25 + col_hash * 4.0;
            let texel = textureSampleLevel(env_rain_tex, env_sampler_repeat, vec2<f32>(input.uv.x, v_scroll), 0.0);
            let alpha = texel.a * rain_str * 0.78;
            if (alpha < 0.03) {
                discard;
            }
            let rain_col = texel.rgb * vec3<f32>(0.86, 0.92, 1.0) * max(amb, 0.16);
            return vec4<f32>(rain_col, alpha);
        } else {
            // Slow falling + dual-sine horizontal swaying drift for snowflakes
            let v_scroll = input.uv.y + t * 0.34 + col_hash * 5.0;
            let sway = sin(t * 1.15 + col_hash * 6.28318) * 0.16
                + sin(t * 0.67 + input.uv.y * 1.4 + col_hash * 11.3) * 0.09;
            let texel = textureSampleLevel(env_snow_tex, env_sampler_repeat, vec2<f32>(input.uv.x + sway, v_scroll), 0.0);
            let alpha = texel.a * rain_str * 0.90;
            if (alpha < 0.03) {
                discard;
            }
            // Shaded by real column light so snow never glows blinding white at night
            let snow_col = texel.rgb * mix(vec3<f32>(0.42, 0.48, 0.62), vec3<f32>(0.96, 0.98, 1.0), day) * max(col_light, 0.15);
            return vec4<f32>(snow_col, alpha);
        }
    }

    // W45: World border dynamic diagonal-striped forcefield wall (`base_mode == 10u`)
    if (base_mode == 10u) {
        let t = globals.sun_dir_time.w;
        let fade = clamp(input.normal.x, 0.0, 1.0);
        let scroll_uv = input.uv + vec2<f32>(t * 0.42, -t * 0.26);
        let tex_s = textureSampleLevel(env_forcefield_tex, env_sampler_repeat, scroll_uv, 0.0);
        // Equal-width 45-degree diagonal stripe fallback guarantees crisp forcefield pattern even with 1x1 fallback
        let diag = fract((input.world_pos.x + input.world_pos.z) * 0.45 + input.world_pos.y * 0.45 - t * 1.15);
        let stripe = smoothstep(0.08, 0.16, diag) * (1.0 - smoothstep(0.46, 0.54, diag));
        let pattern = max(tex_s.a * (0.45 + 0.55 * stripe), stripe * 0.78);
        let alpha = clamp(pattern * fade * 0.62, 0.0, 0.72);
        if (alpha < 0.02) {
            discard;
        }
        let glow = 0.75 + 0.35 * stripe;
        return vec4<f32>(input.color * glow, alpha);
    }

    // W22: Decode per-entity real (sky_light, block_light, hurt_flash) packed into `tex_mode`
    let has_custom_light = (input.tex_mode & 0x40u) != 0u;
    let sky_lvl = select(1.0, f32((input.tex_mode >> 8u) & 0xFu) / 15.0, has_custom_light);
    let blk_lvl = select(0.0, f32((input.tex_mode >> 12u) & 0xFu) / 15.0, has_custom_light);
    let hurt_flash = f32((input.tex_mode >> 16u) & 0xFFu) / 255.0;

    let time = globals.sun_dir_time.w;
    let delta_cam = input.world_pos - globals.camera_pos.xyz;
    let cam_dist = length(delta_cam);
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), -delta_cam / max(cam_dist, 0.0001), cam_dist > 0.0001);
    let hand_lvl = f32((globals.render_meta.y >> 16u) & 0xFu) / 15.0;
    let hand_radius = max(hand_lvl * 14.5, 0.001);
    let hand_atten = select(
        0.0,
        pow(clamp(1.0 - cam_dist / hand_radius, 0.0, 1.0), 1.85) * hand_lvl * (0.45 + 0.55 * max(dot(n, view_dir), 0.0)),
        hand_lvl > 0.01 && has_custom_light,
    );
    let sky_curve = entity_vanilla_light_curve(sky_lvl);
    let blk_curve = entity_vanilla_light_curve(max(blk_lvl, hand_atten * 0.92));
    let sunset = smoothstep(-0.22, 0.04, sun_dir.y) * (1.0 - smoothstep(0.08, 0.34, sun_dir.y));

    var shaded = vec3<f32>(0.0);
    if (emissive > 0.5) {
        shaded = base_col;
    } else if (!pbr_mode) {
        // 1:1 Mojang LightTexture.java lightmap curve (identical to shader.wgsl) + dual-directional entity shading
        let light0 = normalize(vec3<f32>(0.2, 1.0, -0.7));
        let light1 = normalize(vec3<f32>(-0.2, 1.0, 0.7));
        let d0 = max(0.0, dot(light0, n));
        let d1 = max(0.0, dot(light1, n));
        let dir_shade = clamp(0.4 + 0.6 * (d0 + d1), 0.4, 1.0);

        let sky_scale = mix(0.055, 1.0, day) * (1.0 - rain * 0.28);
        let sky_day_col = mix(vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.76, 0.80, 0.86), rain * 0.75);
        let sky_night_col = vec3<f32>(0.42, 0.54, 0.92);
        var sky_col = mix(sky_night_col, sky_day_col, day);
        sky_col = mix(sky_col, vec3<f32>(1.06, 0.82, 0.66), sunset * 0.45 * (1.0 - rain * 0.75));
        let sky_rgb = sky_col * (sky_curve * sky_scale);

        let torch_flicker = 1.0 + (sin(time * 7.3) * 0.014 + sin(time * 13.7) * 0.008) * step(0.02, blk_curve);
        let v = clamp(blk_curve * torch_flicker, 0.0, 1.0);
        let blk_srgb = vec3<f32>(
            v,
            v * ((v * 0.56 + 0.44) * 0.56 + 0.44),
            v * (v * v * 0.52 + 0.34),
        );
        let blk_rgb = pow(clamp(blk_srgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.85)) * vec3<f32>(1.12, 0.86, 0.50);

        var lightmap = vec3<f32>(0.0);
        if (dim == 1u) {
            let nether_amb = vec3<f32>(0.38, 0.24, 0.22);
            lightmap = clamp(nether_amb + blk_rgb * 0.92, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (dim == 2u) {
            let end_amb = vec3<f32>(0.42, 0.38, 0.52);
            lightmap = clamp(end_amb + blk_rgb * 0.88, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            let eff_sky = sky_curve * sky_scale;
            let dark_env = 1.0 - smoothstep(0.06, 0.36, eff_sky);
            let torch_warmth = mix(vec3<f32>(1.0), vec3<f32>(1.18, 0.92, 0.62), dark_env * smoothstep(0.02, 0.55, blk_curve));
            lightmap = clamp(sky_rgb + blk_rgb * torch_warmth * (1.0 - sky_rgb * 0.40), vec3<f32>(0.0), vec3<f32>(1.0));
            lightmap = mix(lightmap, vec3<f32>(0.68, 0.70, 0.75), 0.010);
        }
        let inv_lm = vec3<f32>(1.0) - lightmap;
        let not_gamma = vec3<f32>(1.0) - inv_lm * inv_lm * inv_lm * inv_lm;
        let gamma_t = clamp((globals.shader_params.w - 0.78) / 0.44, 0.0, 1.0);
        lightmap = mix(lightmap, not_gamma, mix(0.04, 0.85, gamma_t));
        lightmap = mix(lightmap, vec3<f32>(0.97, 0.98, 1.0), clamp(night_vision, 0.0, 1.0) * 0.88);
        if (dim == 0u) {
            lightmap += vec3<f32>(0.78, 0.86, 1.0) * thunder * sky_curve;
        }
        shaded = base_col * dir_shade * lightmap;
    } else {
        let shadow_vis = select(1.0, sample_entity_shadow(input.world_pos, n), dim == 0u && has_custom_light);
        let ndotl = max(dot(n, sun_dir), 0.0);
        let sky_fac = select(sky_curve, 0.0, dim != 0u);
        let cave_amb = select(0.025, 0.24, dim != 0u);
        let ambient = cave_amb + mix(0.08, 0.38, day) * sky_fac + night_vision * 0.48 + thunder * 0.40 * sky_fac;
        let sun_col = mix(vec3<f32>(1.10, 0.65, 0.35), vec3<f32>(1.08, 1.00, 0.88), smoothstep(0.0, 0.45, sun_dir.y));
        let torch_col = vec3<f32>(1.15, 0.74, 0.36) * blk_curve * 1.10;
        let light = vec3<f32>(ambient) + sun_col * ndotl * 0.82 * day * sky_fac * shadow_vis + torch_col;
        let x = base_col * light * globals.shader_params.w;
        shaded = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // Authentic Vanilla damage red overlay (`hurt_flash`)
    if (hurt_flash > 0.01) {
        shaded = mix(shaded, vec3<f32>(0.92, 0.14, 0.12), clamp(hurt_flash * 0.72, 0.0, 0.68));
    }

    // Vanilla Enchantment Glint (respects Accessibility Glint Speed & Glint Strength)
    if (enchanted) {
        let glint_spd = f32((globals.render_meta.y >> 26u) & 7u) / 4.0;
        let glint_str = f32((globals.render_meta.y >> 29u) & 7u) / 5.0;
        if (glint_str > 0.01) {
            let t = globals.sun_dir_time.w * glint_spd;
            let g1 = sin((input.uv.x * 9.0 + input.uv.y * 6.0) + t * 3.8);
            let g2 = sin((input.uv.x * 7.0 - input.uv.y * 11.0) - t * 2.9);
            let glint = pow(clamp(0.5 + 0.5 * (g1 * 0.55 + g2 * 0.45), 0.0, 1.0), 3.0);
            shaded += vec3<f32>(0.54, 0.18, 0.96) * glint * 0.58 * glint_str;
        }
    }

    // W18: Unified cylindrical distance fog + biome horizon/Nether fog + underwater fog matching shader.wgsl 1:1
    let delta = input.world_pos - globals.camera_pos.xyz;
    let dist = length(delta);
    let cyl_dist = max(length(delta.xz), abs(delta.y));
    let ow_fog_end = max(globals.fog_cloud_params.x, 32.0);
    let ow_fog_start = max(ow_fog_end * 0.72, ow_fog_end - 24.0);
    let fog_start = select(select(ow_fog_start, 10.0, dim == 1u), 36.0, dim == 2u);
    let fog_end = select(select(ow_fog_end, 96.0, dim == 1u), 116.0, dim == 2u);
    let is_nether_dim = dim == 1u;
    let sky_exp = select(clamp(globals.camera_pos.w, 0.0, 1.0), 1.0, is_nether_dim);
    let fog_base = smoothstep(fog_start, fog_end, cyl_dist);
    let fog_amt = select(
        clamp(fog_base * mix(0.28, 1.0, sky_exp) + rain * sky_exp * smoothstep(12.0, 72.0, dist) * 0.56, 0.0, 1.0),
        clamp(fog_base, 0.0, 1.0),
        is_nether_dim,
    );
    let base_day_horizon = select(vec3<f32>(0.50, 0.67, 1.00), vec3<f32>(0.64, 0.84, 0.99), pbr_mode);
    let day_horizon = mix(base_day_horizon, globals.biome_fog_color.rgb, clamp(globals.biome_fog_color.w, 0.0, 1.0));
    let night_horizon = select(vec3<f32>(0.0065, 0.010, 0.028), vec3<f32>(0.045, 0.075, 0.16), pbr_mode);
    var fog_col = mix(night_horizon, day_horizon, day);
    let rain_sky = mix(vec3<f32>(0.020, 0.028, 0.048), vec3<f32>(0.18, 0.22, 0.28), day);
    fog_col = mix(fog_col, rain_sky, clamp(rain * 0.82 + thunder * 0.14, 0.0, 0.92));
    fog_col = mix(vec3<f32>(0.014, 0.015, 0.020), fog_col, sky_exp);
    if (is_nether_dim) {
        fog_col = mix(vec3<f32>(0.20, 0.032, 0.028), globals.biome_fog_color.rgb, clamp(globals.biome_fog_color.w, 0.0, 1.0));
    } else if (dim == 2u) {
        fog_col = vec3<f32>(0.036, 0.018, 0.058);
    }
    shaded = mix(shaded, fog_col, fog_amt);

    if (uw > 0.001) {
        let uw_dist = max(globals.biome_water_fog_color.w, 8.0);
        let uw_fog = clamp(1.0 - exp(-dist * (2.6 / uw_dist)), 0.0, 0.96) * uw;
        let uw_col = globals.biome_water_fog_color.rgb * (0.36 + 0.64 * day + night_vision * 0.35);
        shaded = mix(shaded, uw_col, uw_fog);
    }
    if (globals.fog_cloud_params.z > 0.5) {
        let lava_fog = smoothstep(0.25, 2.0, dist);
        shaded = mix(shaded, vec3<f32>(0.62, 0.12, 0.015), lava_fog);
    }

    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), out_alpha);
}
