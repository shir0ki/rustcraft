// RustCraft 1:1 Vanilla + Pluggable Shader Pack WGSL Shaders:
// - Pure Vanilla mode (`shader_params.x < 0.5`):
//   * Exact Mojang directional face shading (+Y 1.0, ±Z 0.8, ±X 0.6, -Y 0.5)
//   * Exact Mojang 16-level non-linear lightmap curve (`x / (3 - 2x)`) with smooth per-vertex lighting
//   * Authentic Vanilla day -> sunrise/sunset horizon glow -> starlit night transitions
//   * Crisp square Vanilla Sun & Moon + classic flat drifting Vanilla clouds
//   * Linear-space biome grass/foliage/water tints & smooth underwater/distance fog (zero artificial tone-map washout)
// - Shader Pack mode (`shader_params.x >= 0.5`, Warm Daylight / Crisp Daylight / Cinematic Golden / custom):
//   * 2048x2048 rotated Poisson-disk PCF soft shadows, Rayleigh/Mie sky, volumetric FBM clouds,
//     wind-waving foliage with subsurface scattering, Fresnel/caustic/moonlit water, wet rain sheen,
//     volumetric sun shafts & ACES tone mapping

// W79: Preprocessable ShaderPackMeta option constants (overridden by `preprocess_wgsl_options`)
const OPT_POM_ENABLED: bool = true;
const OPT_SSR_ENABLED: bool = true;
const OPT_COLORED_SHADOWS: bool = true;
const OPT_FOLIAGE_WIND: bool = true;
const OPT_TONEMAPPER: u32 = 0u; // 0 = ACES, 1 = AgX, 2 = Neutral
const OPT_SHADOW_SOFTNESS: f32 = 1.0;
const OPT_CLOUD_DENSITY: f32 = 1.0;
const OPT_WATER_WAVE: f32 = 1.0;

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir_time: vec4<f32>,   // xyz = sun dir, w = elapsed secs
    render_meta: vec4<u32>,    // x = atlas_cols, y = dimension_id, z = steve_skin_base, w = fallback_stone_tile
    shader_params: vec4<f32>,     // x = shader_pbr_enabled, y = night_vision, z = underwater_blend (0..1), w = exposure
    weather_params: vec4<f32>, // x = rain_strength, y = thunder_flash, z = break_progress (0..1), w = moon_phase (0..7)
    break_block: vec4<f32>,    // xyz = world coords of block being mined, w = active (0/1)
    biome_sky_color: vec4<f32>,
    biome_fog_color: vec4<f32>,
    biome_water_fog_color: vec4<f32>, // rgb = smoothed linear underwater fog, w = visibility dist
    fog_cloud_params: vec4<f32>,      // x = overworld fog_end, y = cloud_height, z = in_lava, w = cloud_distance
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(0) @binding(1)
var shadow_map: texture_depth_2d_array;

@group(0) @binding(2)
var shadow_sampler: sampler_comparison;

@group(0) @binding(3)
var atlas_tex: texture_2d<f32>;

@group(0) @binding(5)
var env_sun_tex: texture_2d<f32>;
@group(0) @binding(6)
var env_moon_tex: texture_2d<f32>;
@group(0) @binding(7)
var env_clouds_tex: texture_2d<f32>;
@group(0) @binding(8)
var env_end_sky_tex: texture_2d<f32>;
@group(0) @binding(9)
var env_rain_tex: texture_2d<f32>;
@group(0) @binding(10)
var env_snow_tex: texture_2d<f32>;
@group(0) @binding(11)
var env_forcefield_tex: texture_2d<f32>;
@group(0) @binding(12)
var env_sampler_clamp: sampler;
@group(0) @binding(13)
var env_sampler_repeat: sampler;
@group(0) @binding(15)
var atlas_normal_tex: texture_2d<f32>;
@group(0) @binding(16)
var atlas_specular_tex: texture_2d<f32>;
@group(0) @binding(17)
var shadow_color_map: texture_2d<f32>;
@group(0) @binding(18)
var scene_opaque_color: texture_2d<f32>;
@group(0) @binding(19)
var scene_opaque_depth: texture_depth_2d;

struct VsIn {
    @location(0) word0: u32,
    @location(1) word1: u32,
    @location(2) word2: u32,
    @location(3) word3: u32,
    @location(4) section_offset: vec4<f32>,
    @location(5) section_grass_tint: vec4<f32>,
    @location(6) section_foliage_tint: vec4<f32>,
    @location(7) section_water_tint: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) tex_id: u32,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) ao: f32,
    @location(4) fog: f32,
    @location(5) world_pos: vec3<f32>,
    @location(6) light_pos: vec4<f32>,
    @location(7) @interpolate(flat) mat_flags: u32,
    @location(8) light_levels: vec2<f32>, // x = smooth sky_light (0..1), y = smooth block_light (0..1)
    @location(9) biome_tint: vec3<f32>,   // 5x5 cross-chunk Vanilla BiomeBlend linear RGB tint * per-vertex RGB8
};

/// Decode 10-bit fixed-point local position (`(v + 1.0) * 32.0`, range -1..+17, 1/32 block = 0.5 model px).
fn decode_local_pos(word0: u32) -> vec3<f32> {
    let qx = f32(word0 & 0x3FFu);
    let qy = f32((word0 >> 10u) & 0x3FFu);
    let qz = f32((word0 >> 20u) & 0x3FFu);
    return (vec3<f32>(qx, qy, qz) - vec3<f32>(32.0)) * (1.0 / 32.0);
}

/// Decode 14-bit octahedral 3D unit normal (7-bit oct_x + 7-bit oct_y in 0..=126).
fn decode_oct_normal(bits: u32) -> vec3<f32> {
    let qx = f32(min(bits & 0x7Fu, 126u));
    let qy = f32(min((bits >> 7u) & 0x7Fu, 126u));
    let ox = (qx / 126.0) * 2.0 - 1.0;
    let oy = (qy / 126.0) * 2.0 - 1.0;
    let oz = 1.0 - abs(ox) - abs(oy);
    var nx = ox;
    var ny = oy;
    if (oz < 0.0) {
        let sx = select(-1.0, 1.0, ox >= 0.0);
        let sy = select(-1.0, 1.0, oy >= 0.0);
        nx = (1.0 - abs(oy)) * sx;
        ny = (1.0 - abs(ox)) * sy;
    }
    return normalize(vec3<f32>(nx, ny, oz));
}

/// Smooth Mojang Vanilla directional face shading for arbitrary 3D normals (exact on ±X/±Y/±Z).
fn vanilla_face_shade(n: vec3<f32>) -> f32 {
    let n2 = n * n;
    let y_shade = select(0.50, 1.00, n.y >= 0.0);
    return n2.x * 0.60 + n2.z * 0.80 + n2.y * y_shade;
}

/// Mojang Vanilla Nether (`constantAmbientLight = true`) directional face shading (±Y=0.90, ±Z=0.80, ±X=0.60).
fn vanilla_face_shade_nether(n: vec3<f32>) -> f32 {
    let n2 = n * n;
    return n2.x * 0.60 + n2.z * 0.80 + n2.y * 0.90;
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

/// Standard ACES Filmic tone mapping curve (Krzysztof Narkowicz, 2015).
fn tonemap_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let mapped = clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
    let luma = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(luma), mapped, 1.10), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tonemap_agx(x: vec3<f32>) -> vec3<f32> {
    // Troy Sobotka AgX-inspired smooth highlight desaturation for natural daylight warmth
    let inset = mat3x3<f32>(
        vec3<f32>(0.84247906, 0.04232824, 0.04237565),
        vec3<f32>(0.07843360, 0.87846864, 0.07843360),
        vec3<f32>(0.07922375, 0.07916613, 0.87914297),
    );
    let outset = mat3x3<f32>(
        vec3<f32>( 1.19687900, -0.05289685, -0.05297163),
        vec3<f32>(-0.09802088,  1.15190313, -0.09804345),
        vec3<f32>(-0.09902974, -0.09896118,  1.15107367),
    );
    var v = max(inset * max(x, vec3<f32>(0.0)), vec3<f32>(1e-6));
    v = clamp((log2(v) + vec3<f32>(12.47393)) / 16.5, vec3<f32>(0.0), vec3<f32>(1.0));
    let v2 = v * v;
    let v4 = v2 * v2;
    let sig = 15.5 * v4 * v2 - 40.14 * v4 * v + 31.96 * v4 - 6.868 * v2 * v + 0.4298 * v2 + 0.1191 * v - 0.00232;
    let out_col = clamp(outset * sig, vec3<f32>(0.0), vec3<f32>(1.0));
    return pow(out_col, vec3<f32>(2.15));
}

fn tonemap_neutral(x: vec3<f32>) -> vec3<f32> {
    // Khronos PBR Neutral: preserves pure Minecraft block hues with gentle highlight rolloff
    let c = max(x, vec3<f32>(0.0));
    let start_comp = 0.76;
    let desat = 0.15;
    let mn = min(c.r, min(c.g, c.b));
    let offset = select(0.04, mn - 6.25 * mn * mn, mn < 0.08);
    var col = c - vec3<f32>(offset);
    let peak = max(col.r, max(col.g, col.b));
    if (peak < start_comp) {
        return clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let d = 1.0 - start_comp;
    let new_peak = 1.0 - d * d / (peak + d - start_comp);
    col *= new_peak / max(peak, 1e-5);
    let g = 1.0 - 1.0 / (desat * (peak - new_peak) + 1.0);
    return clamp(mix(col, vec3<f32>(new_peak), g), vec3<f32>(0.0), vec3<f32>(1.0));
}

/// Selectable public-standard filmic tonemapper:
/// - 0: ACES Filmic (Krzysztof Narkowicz, 2015)
/// - 1: AgX 6th-order polynomial fit (Troy Sobotka / Blender AgX)
/// - 2: Khronos PBR Neutral (Khronos Group, 2024)
fn filmic_tonemap(x: vec3<f32>) -> vec3<f32> {
    if (OPT_TONEMAPPER == 1u) {
        return tonemap_agx(x);
    } else if (OPT_TONEMAPPER == 2u) {
        return tonemap_neutral(x);
    }
    return tonemap_aces(x);
}

