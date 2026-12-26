// 2D HUD, crosshair, glyph font atlas, menus, inventory & textured item icons.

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


@group(0) @binding(3)
var atlas_tex: texture_2d<f32>;

@group(0) @binding(4)
var entity_atlas_tex: texture_2d<f32>;


@group(0) @binding(14)
var glyph_atlas_tex: texture_2d<f32>;

@group(0) @binding(15)
var glyph_atlas_sampler: sampler;

@group(0) @binding(14)
var gui_block_icon_tex: texture_2d<f32>;


struct HudIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

struct HudOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn hud_vs(input: HudIn) -> HudOut {
    var out: HudOut;
    out.pos = vec4<f32>(input.pos, 0.0, 1.0);
    out.color = input.color;
    out.uv = input.uv;
    return out;
}

@fragment
fn hud_fs(input: HudOut) -> @location(0) vec4<f32> {
    if (input.uv.x >= 0.0) {
        let glyph = textureSampleLevel(glyph_atlas_tex, glyph_atlas_sampler, input.uv, 0.0);
        let alpha = glyph.a * input.color.a;
        if (alpha < 0.01) {
            discard;
        }
        return vec4<f32>(glyph.rgb * input.color.rgb, alpha);
    }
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
    let is_gui_icon = (input.tile_idx & 0x40000000u) != 0u;
    let is_entity_atlas = (input.tile_idx & 0x20000000u) != 0u;
    var sample: vec4<f32>;
    if (is_gui_icon) {
        let dims = textureDimensions(gui_block_icon_tex);
        let px = clamp(i32(floor(input.uv.x * f32(dims.x))), 0, i32(dims.x) - 1);
        let py = clamp(i32(floor(input.uv.y * f32(dims.y))), 0, i32(dims.y) - 1);
        sample = textureLoad(gui_block_icon_tex, vec2<i32>(px, py), 0);
    } else if (is_entity_atlas) {
        let dims = textureDimensions(entity_atlas_tex);
        let px = clamp(i32(floor(input.uv.x * f32(dims.x))), 0, i32(dims.x) - 1);
        let py = clamp(i32(floor(input.uv.y * f32(dims.y))), 0, i32(dims.y) - 1);
        sample = textureLoad(entity_atlas_tex, vec2<i32>(px, py), 0);
    } else {
        let raw_tile = input.tile_idx & 0x1FFFFFFFu;
        let cols = globals.render_meta.x;
        let col = raw_tile % cols;
        let row = raw_tile / cols;
        let px = min(u32(clamp(input.uv.x, 0.0, 0.999) * 16.0), 15u);
        let py = min(u32(clamp(input.uv.y, 0.0, 0.999) * 16.0), 15u);
        let coord = vec2<i32>(i32(col * 16u + px), i32(row * 16u + py));
        sample = textureLoad(atlas_tex, coord, 0);
    }
    if (sample.a < 0.1) {
        discard;
    }
    var rgb = sample.rgb * input.tint.rgb;
    if (enchanted) {
        let glint_spd = f32((globals.render_meta.y >> 26u) & 7u) / 4.0;
        let glint_str = f32((globals.render_meta.y >> 29u) & 7u) / 5.0;
        if (glint_str > 0.01) {
            let t = globals.sun_dir_time.w * glint_spd;
            let g1 = sin((input.uv.x * 6.5 + input.uv.y * 10.5 - t * 2.2) * 3.14159) * 0.5 + 0.5;
            let g2 = sin((input.uv.x * -5.0 + input.uv.y * 8.5 - t * 1.6) * 3.14159) * 0.5 + 0.5;
            let sheen = (pow(g1, 3.0) * 0.42 + pow(g2, 3.0) * 0.28) * glint_str;
            rgb = min(rgb + vec3<f32>(0.58, 0.24, 0.96) * sheen, vec3<f32>(1.0));
        }
    }
    return vec4<f32>(rgb, sample.a * input.tint.a);
}
