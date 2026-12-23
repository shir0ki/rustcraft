// Lightweight pure-WGSL overlay & 3D entity shaders:
// 1. 3D target block wireframe outline (`line_vs` / `line_fs`)
// 2. 3D shaded voxel entities, particles, rain streaks & held hand/tool (`entity_vs` / `entity_fs`)
// 3. 2D solid crosshair, hotbar, survival HUD, menus, inventory, crafting, furnace (`hud_vs` / `hud_fs`)
// 4. 2D real vanilla atlas-textured icons (`hud_tex_vs` / `hud_tex_fs`)

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir_time: vec4<f32>,
    render_meta: vec4<u32>,
    bsl_params: vec4<f32>,
    weather_params: vec4<f32>,
    break_block: vec4<f32>,
    biome_sky_color: vec4<f32>,
    biome_fog_color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(0) @binding(3)
var atlas_tex: texture_2d<f32>;

struct LineIn {
    @location(0) pos: vec3<f32>,
};

@vertex
fn line_vs(input: LineIn) -> @builtin(position) vec4<f32> {
    var clip = globals.view_proj * vec4<f32>(input.pos, 1.0);
    // Tiny depth bias pulls the 1:1 Vanilla black block outline slightly toward camera (zero Z-fighting)
    clip.z -= 0.00035 * clip.w;
    return clip;
}

@fragment
fn line_fs() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.58);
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
    out.clip_pos = globals.view_proj * vec4<f32>(input.pos, 1.0);
    out.normal = input.normal;
    out.color = input.color;
    out.world_pos = input.pos;
    out.uv = input.uv;
    out.tex_mode = input.tex_mode;
    out.tex_id = input.tex_id;
    return out;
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
    let bsl = globals.bsl_params.x > 0.5;
    let night_vision = globals.bsl_params.y;
    let uw = clamp(globals.bsl_params.z, 0.0, 1.0);
    let rain = globals.weather_params.x;
    let thunder = globals.weather_params.y;
    let sun_dir = normalize(globals.sun_dir_time.xyz);
    let day = smoothstep(-0.18, 0.25, sun_dir.y);
    let n = normalize(input.normal);
    let dim = globals.render_meta.y & 0xFFu;

    let base_mode = input.tex_mode & 0x0Fu;
    let enchanted = (input.tex_mode & 0x10u) != 0u;
    var base_col = input.color;
    var emissive = 0.0;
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

    var shaded = vec3<f32>(0.0);
    if (emissive > 0.5) {
        shaded = base_col;
    } else if (!bsl) {
        // Exact Mojang Vanilla `minecraft_mix_light` dual-directional entity shading
        let light0 = normalize(vec3<f32>(0.2, 1.0, -0.7));
        let light1 = normalize(vec3<f32>(-0.2, 1.0, 0.7));
        let d0 = max(0.0, dot(light0, n));
        let d1 = max(0.0, dot(light1, n));
        let dir_shade = clamp(0.4 + 0.6 * (d0 + d1), 0.4, 1.0);
        var lum = vec3<f32>(1.0);
        if (dim == 1u) {
            lum = vec3<f32>(0.62, 0.42, 0.38);
        } else if (dim == 2u) {
            lum = vec3<f32>(0.64, 0.58, 0.76);
        } else {
            let sky_scale = mix(0.10, 1.0, day) * (1.0 - rain * 0.24);
            let sky_tint = mix(vec3<f32>(0.50, 0.62, 0.96), vec3<f32>(1.0, 1.0, 1.0), day);
            lum = clamp(sky_tint * sky_scale + vec3<f32>(night_vision * 0.65 + thunder * 0.5), vec3<f32>(0.06), vec3<f32>(1.0));
        }
        shaded = base_col * dir_shade * lum;
    } else {
        let ndotl = max(dot(n, sun_dir), 0.0);
        let ambient = mix(0.20, 0.45, day) + night_vision * 0.48 + thunder * 0.45;
        let sun_col = mix(vec3<f32>(1.10, 0.65, 0.35), vec3<f32>(1.08, 1.00, 0.88), smoothstep(0.0, 0.45, sun_dir.y));
        let light = vec3<f32>(ambient) + sun_col * ndotl * 0.78 * day;
        let x = base_col * light * globals.bsl_params.w;
        shaded = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // Vanilla Enchantment Glint (dual-scrolling diagonal purple-magenta additive sheen)
    if (enchanted) {
        let t = globals.sun_dir_time.w;
        let g1 = sin((input.uv.x * 9.0 + input.uv.y * 6.0) + t * 3.8);
        let g2 = sin((input.uv.x * 7.0 - input.uv.y * 11.0) - t * 2.9);
        let glint = pow(clamp(0.5 + 0.5 * (g1 * 0.55 + g2 * 0.45), 0.0, 1.0), 3.0);
        shaded += vec3<f32>(0.54, 0.18, 0.96) * glint * 0.58;
    }

    // Seamless Vanilla cylindrical distance fog + underwater fog so entities never pop out of fog
    let delta = input.world_pos - globals.camera_pos.xyz;
    let dist = length(delta);
    let cyl_dist = max(length(delta.xz), abs(delta.y));
    let fog_start = select(select(76.0, 22.0, dim == 1u), 36.0, dim == 2u);
    let fog_end = select(select(164.0, 88.0, dim == 1u), 116.0, dim == 2u);
    let fog_amt = clamp(smoothstep(fog_start, fog_end, cyl_dist) + rain * smoothstep(14.0, 82.0, dist) * 0.46, 0.0, 1.0);
    var fog_col = mix(vec3<f32>(0.0065, 0.010, 0.028), vec3<f32>(0.50, 0.67, 1.00), day);
    fog_col = mix(fog_col, mix(vec3<f32>(0.025, 0.035, 0.055), vec3<f32>(0.24, 0.28, 0.34), day), rain * 0.80);
    if (dim == 1u) {
        fog_col = vec3<f32>(0.20, 0.032, 0.028);
    } else if (dim == 2u) {
        fog_col = vec3<f32>(0.095, 0.050, 0.145);
    }
    shaded = mix(shaded, fog_col, fog_amt);

    if (uw > 0.001) {
        let uw_fog = clamp(1.0 - exp(-dist * 0.072), 0.0, 0.92) * uw;
        let uw_col = vec3<f32>(0.03, 0.18, 0.38) * (0.40 + 0.60 * day + night_vision * 0.35);
        shaded = mix(shaded, uw_col, uw_fog);
    }

    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

struct HudIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct HudOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn hud_vs(input: HudIn) -> HudOut {
    var out: HudOut;
    out.pos = vec4<f32>(input.pos, 0.0, 1.0);
    out.color = input.color;
    return out;
}

@fragment
fn hud_fs(input: HudOut) -> @location(0) vec4<f32> {
    return input.color;
}

struct HudTexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tile_idx: u32,
    @location(3) tint: vec4<f32>,
};

struct HudTexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) tile_idx: u32,
    @location(2) tint: vec4<f32>,
};

@vertex
fn hud_tex_vs(input: HudTexIn) -> HudTexOut {
    var out: HudTexOut;
    out.pos = vec4<f32>(input.pos, 0.0, 1.0);
    out.uv = input.uv;
    out.tile_idx = input.tile_idx;
    out.tint = input.tint;
    return out;
}

@fragment
fn hud_tex_fs(input: HudTexOut) -> @location(0) vec4<f32> {
    let enchanted = (input.tile_idx & 0x80000000u) != 0u;
    let raw_tile = input.tile_idx & 0x7FFFFFFFu;
    let cols = globals.render_meta.x;
    let col = raw_tile % cols;
    let row = raw_tile / cols;
    let px = min(u32(clamp(input.uv.x, 0.0, 0.999) * 16.0), 15u);
    let py = min(u32(clamp(input.uv.y, 0.0, 0.999) * 16.0), 15u);
    let coord = vec2<i32>(i32(col * 16u + px), i32(row * 16u + py));
    let sample = textureLoad(atlas_tex, coord, 0);
    if (sample.a < 0.1) {
        discard;
    }
    var rgb = sample.rgb * input.tint.rgb;
    if (enchanted) {
        let t = globals.sun_dir_time.w;
        let g1 = sin((input.uv.x * 6.5 + input.uv.y * 10.5 - t * 2.2) * 3.14159) * 0.5 + 0.5;
        let g2 = sin((input.uv.x * -5.0 + input.uv.y * 8.5 - t * 1.6) * 3.14159) * 0.5 + 0.5;
        let sheen = pow(g1, 3.0) * 0.42 + pow(g2, 3.0) * 0.28;
        rgb = min(rgb + vec3<f32>(0.58, 0.24, 0.96) * sheen, vec3<f32>(1.0));
    }
    return vec4<f32>(rgb, sample.a * input.tint.a);
}
