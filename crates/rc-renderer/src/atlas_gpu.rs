use wgpu::util::DeviceExt;

use rc_assets::{ATLAS_COLS, VanillaAtlas};

use super::GpuRenderer;

/// Compute valid mip level count (`1..=ATLAS_MIP_LEVELS`) for an atlas of `(width, height)`.
pub(super) fn atlas_mip_level_count(width: u32, height: u32, max_mip_levels: u8) -> u32 {
    let requested = (max_mip_levels.min(4) as u32) + 1;
    let min_dim = width.min(height).max(1);
    let max_supported = (32 - min_dim.leading_zeros()).clamp(1, rc_assets::ATLAS_MIP_LEVELS);
    requested.clamp(1, max_supported)
}

/// Unified level-by-level RGBA8 mipmap upload helper shared by diffuse and LabPBR atlases.
pub(super) fn upload_rgba_mip_chain(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    base_rgba: &[u8],
    mip_levels: &[Vec<u8>],
    mip_level_count: u32,
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        base_rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    for lvl in 1..mip_level_count {
        let Some(mip_bytes) = mip_levels.get((lvl - 1) as usize) else {
            break;
        };
        let mw = (width >> lvl).max(1);
        let mh = (height >> lvl).max(1);
        if mip_bytes.len() < (mw * mh * 4) as usize {
            continue;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: lvl,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            mip_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(mw * 4),
                rows_per_image: Some(mh),
            },
            wgpu::Extent3d {
                width: mw,
                height: mh,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Upload Level 0 (`atlas.rgba`) and CPU-precomputed zero-bleed Levels `1..mip_level_count`
/// into an existing GPU atlas texture.
pub(super) fn upload_atlas_all_mips(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    atlas: &VanillaAtlas,
    mip_level_count: u32,
) {
    upload_rgba_mip_chain(
        queue,
        texture,
        atlas.width,
        atlas.height,
        &atlas.rgba,
        &atlas.mip_levels,
        mip_level_count,
    );
}

/// Create the multi-mip `Rgba8UnormSrgb` vanilla atlas texture and upload all mip levels (`0..mip_level_count`).
pub(super) fn create_atlas_texture_and_upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: &VanillaAtlas,
    mip_level_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rustcraft-vanilla-atlas"),
        size: wgpu::Extent3d {
            width: atlas.width,
            height: atlas.height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_atlas_all_mips(queue, &atlas_tex, atlas, mip_level_count);
    let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
    (atlas_tex, atlas_view)
}

/// Upload all linear LabPBR 1.3 mip levels (`0..mip_level_count`) for `atlas_normal_tex` or `atlas_specular_tex`.
pub(super) fn upload_pbr_atlas_all_mips(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    base_rgba: &[u8],
    mip_levels: &[Vec<u8>],
    mip_level_count: u32,
) {
    upload_rgba_mip_chain(
        queue,
        texture,
        width,
        height,
        base_rgba,
        mip_levels,
        mip_level_count,
    );
}

/// Create a multi-mip linear `Rgba8Unorm` LabPBR atlas texture (`atlas_normal_tex` or `atlas_specular_tex`).
pub(super) fn create_pbr_atlas_texture_and_upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    base_rgba: &[u8],
    mip_levels: &[Vec<u8>],
    mip_level_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_pbr_atlas_all_mips(
        queue,
        &tex,
        width,
        height,
        base_rgba,
        mip_levels,
        mip_level_count,
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

/// Update a single animated 16x16 tile across Level 0 and its zero-bleed Levels `1..mip_level_count`.
pub(super) fn upload_atlas_tile_with_mips(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    tile_index: u32,
    tile16: &[u8; (rc_assets::TILE_SIZE * rc_assets::TILE_SIZE * 4) as usize],
    mip_level_count: u32,
) {
    let tile_sz = rc_assets::TILE_SIZE;
    let col = tile_index % rc_assets::ATLAS_COLS;
    let row = tile_index / rc_assets::ATLAS_COLS;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: col * tile_sz,
                y: row * tile_sz,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        tile16,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(tile_sz * 4),
            rows_per_image: Some(tile_sz),
        },
        wgpu::Extent3d {
            width: tile_sz,
            height: tile_sz,
            depth_or_array_layers: 1,
        },
    );
    if mip_level_count <= 1 {
        return;
    }
    let pyr = rc_assets::generate_tile_mip_pyramid(tile16);
    for lvl in 1..mip_level_count {
        let (mip_bytes, td) = pyr.level_slice(lvl);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: lvl,
                origin: wgpu::Origin3d {
                    x: col * td,
                    y: row * td,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            mip_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(td * 4),
                rows_per_image: Some(td),
            },
            wgpu::Extent3d {
                width: td,
                height: td,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Upload the packed 2D `EntityTextureAtlas` RGBA8 buffer to its GPU texture (Level 0, pixel-exact Nearest).
pub(super) fn upload_entity_atlas(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    entity_atlas: &rc_assets::EntityTextureAtlas,
) {
    let w = entity_atlas.width.max(1);
    let h = entity_atlas.height.max(1);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &entity_atlas.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

/// Create the 2D `Rgba8UnormSrgb` entity texture atlas and upload the packed CPU RGBA8 buffer.
pub(super) fn create_entity_atlas_texture_and_upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    entity_atlas: &rc_assets::EntityTextureAtlas,
) -> (wgpu::Texture, wgpu::TextureView) {
    let w = entity_atlas.width.max(1);
    let h = entity_atlas.height.max(1);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rustcraft-entity-atlas"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_entity_atlas(queue, &tex, entity_atlas);
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

/// Create and upload an `Rgba8UnormSrgb` 2D environment texture (`sun`, `moon_phases`, `clouds`, `end_sky`, `rain`, `snow`, `forcefield`).
pub(super) fn create_env_texture_and_upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    img: &rc_assets::EnvTextureImage,
) -> (wgpu::Texture, wgpu::TextureView) {
    let width = img.width.max(1);
    let height = img.height.max(1);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_env_texture(queue, &texture, img);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

pub(super) fn upload_env_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    img: &rc_assets::EnvTextureImage,
) {
    let width = img.width.max(1);
    let height = img.height.max(1);
    let expected = (width * height * 4) as usize;
    let fallback;
    let data: &[u8] = if img.rgba.len() == expected {
        &img.rgba
    } else {
        fallback = vec![255u8; expected];
        &fallback
    };
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// Extract a 16×16 RGBA tile from the loaded Vanilla atlas and run `rc_mesh::item_model`
/// greedy-merged 3D voxel extrusion (cached once per `tile_idx` on `WorldRenderer`).
pub(super) fn extrude_atlas_tile(
    atlas_rgba: &[u8],
    atlas_width: u32,
    atlas_height: u32,
    tile_idx: u32,
) -> Vec<rc_mesh::item_model::ItemMeshQuad> {
    const TILE_PX: u32 = 16;
    let col = tile_idx % ATLAS_COLS;
    let row = tile_idx / ATLAS_COLS;
    let x0 = col.saturating_mul(TILE_PX);
    let y0 = row.saturating_mul(TILE_PX);
    if x0 + TILE_PX > atlas_width || y0 + TILE_PX > atlas_height {
        return Vec::new();
    }
    let mut tile = vec![0u8; (TILE_PX * TILE_PX * 4) as usize];
    let row_stride = (atlas_width * 4) as usize;
    for py in 0..TILE_PX {
        let src_off = ((y0 + py) as usize) * row_stride + (x0 as usize) * 4;
        let dst_off = (py * TILE_PX * 4) as usize;
        let len = (TILE_PX * 4) as usize;
        if src_off + len <= atlas_rgba.len() {
            tile[dst_off..dst_off + len].copy_from_slice(&atlas_rgba[src_off..src_off + len]);
        }
    }
    rc_mesh::item_model::extrude_item_texture_rgba(TILE_PX, TILE_PX, &tile).unwrap_or_default()
}

pub(super) struct EnvGpuSlot {
    tex: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl EnvGpuSlot {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        img: &rc_assets::EnvTextureImage,
    ) -> Self {
        let width = img.width.max(1);
        let height = img.height.max(1);
        let (tex, view) = create_env_texture_and_upload(device, queue, label, img);
        Self {
            tex,
            view,
            width,
            height,
        }
    }

    /// Returns `true` if the texture was recreated and bind groups must be rebuilt.
    pub(super) fn reload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        img: &rc_assets::EnvTextureImage,
    ) -> bool {
        let width = img.width.max(1);
        let height = img.height.max(1);
        if width != self.width || height != self.height {
            let (tex, view) = create_env_texture_and_upload(device, queue, label, img);
            self.tex = tex;
            self.view = view;
            self.width = width;
            self.height = height;
            true
        } else {
            upload_env_texture(queue, &self.tex, img);
            false
        }
    }
}

pub(super) struct EnvGpuTextures {
    pub(super) sun: EnvGpuSlot,
    pub(super) moon_phases: EnvGpuSlot,
    pub(super) clouds: EnvGpuSlot,
    pub(super) end_sky: EnvGpuSlot,
    pub(super) rain: EnvGpuSlot,
    pub(super) snow: EnvGpuSlot,
    pub(super) forcefield: EnvGpuSlot,
    pub(super) sampler_clamp: wgpu::Sampler,
    pub(super) sampler_repeat: wgpu::Sampler,
}

impl EnvGpuTextures {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        env: &rc_assets::EnvironmentTextures,
    ) -> Self {
        let sampler_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-env-sampler-clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-env-sampler-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Self {
            sun: EnvGpuSlot::new(device, queue, "rustcraft-env-sun", &env.sun),
            moon_phases: EnvGpuSlot::new(device, queue, "rustcraft-env-moon", &env.moon_phases),
            clouds: EnvGpuSlot::new(device, queue, "rustcraft-env-clouds", &env.clouds),
            end_sky: EnvGpuSlot::new(device, queue, "rustcraft-env-end-sky", &env.end_sky),
            rain: EnvGpuSlot::new(device, queue, "rustcraft-env-rain", &env.rain),
            snow: EnvGpuSlot::new(device, queue, "rustcraft-env-snow", &env.snow),
            forcefield: EnvGpuSlot::new(device, queue, "rustcraft-env-forcefield", &env.forcefield),
            sampler_clamp,
            sampler_repeat,
        }
    }

    pub(super) fn reload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        env: &rc_assets::EnvironmentTextures,
    ) -> bool {
        let mut rebuild = false;
        rebuild |= self
            .sun
            .reload(device, queue, "rustcraft-env-sun", &env.sun);
        rebuild |= self
            .moon_phases
            .reload(device, queue, "rustcraft-env-moon", &env.moon_phases);
        rebuild |= self
            .clouds
            .reload(device, queue, "rustcraft-env-clouds", &env.clouds);
        rebuild |= self
            .end_sky
            .reload(device, queue, "rustcraft-env-end-sky", &env.end_sky);
        rebuild |= self
            .rain
            .reload(device, queue, "rustcraft-env-rain", &env.rain);
        rebuild |= self
            .snow
            .reload(device, queue, "rustcraft-env-snow", &env.snow);
        rebuild |=
            self.forcefield
                .reload(device, queue, "rustcraft-env-forcefield", &env.forcefield);
        rebuild
    }
}

pub(super) struct PanoramaGpu {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) uniform_buf: wgpu::Buffer,
}

const PANORAMA_WGSL: &str = r#"
struct PanoUniform {
    params: vec4<f32>, // x = elapsed_secs, y = aspect, z = blur_amount (0..1), w = unused
};
@group(0) @binding(0) var<uniform> pano: PanoUniform;
@group(0) @binding(1) var pano_cube: texture_cube<f32>;
@group(0) @binding(2) var pano_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn panorama_vs(@builtin(vertex_index) vid: u32) -> VsOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(pts[vid], 0.0, 1.0);
    out.ndc = pts[vid];
    return out;
}

fn dir_for_ndc(ndc: vec2<f32>, aspect: f32, yaw: f32, pitch: f32) -> vec3<f32> {
    // 85-deg vertical FOV matching Vanilla Minecraft title panorama
    let tan_half_fov = 0.91633;
    let d0 = normalize(vec3<f32>(ndc.x * aspect * tan_half_fov, ndc.y * tan_half_fov, 1.0));
    let cp = cos(pitch);
    let sp = sin(pitch);
    let d1 = vec3<f32>(d0.x, d0.y * cp - d0.z * sp, d0.y * sp + d0.z * cp);
    let cy = cos(yaw);
    let sy = sin(yaw);
    return vec3<f32>(d1.x * cy + d1.z * sy, d1.y, -d1.x * sy + d1.z * cy);
}

@fragment
fn panorama_fs(in: VsOut) -> @location(0) vec4<f32> {
    let t = pano.params.x;
    let aspect = max(pano.params.y, 0.5);
    let blur = pano.params.z;
    // Calm Vanilla Minecraft title panorama drift (~1 revolution per 4.5 minutes)
    let yaw = t * 0.022;
    let pitch = sin(t * 0.04) * 0.025 - 0.04;

    if (blur < 0.05) {
        let dir = dir_for_ndc(in.ndc, aspect, yaw, pitch);
        return vec4<f32>(textureSample(pano_cube, pano_sampler, dir).rgb, 1.0);
    }

    // Silky 25-tap (5x5) Gaussian frosted-glass blur for 26.4.1 submenus
    let step_r = 0.0062 * blur;
    var acc = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var ix = -2; ix <= 2; ix = ix + 1) {
        for (var iy = -2; iy <= 2; iy = iy + 1) {
            let dist2 = f32(ix * ix + iy * iy);
            let w = exp(-dist2 * 0.28);
            let off = vec2<f32>(f32(ix) * step_r / aspect, f32(iy) * step_r);
            let dir = dir_for_ndc(in.ndc + off, aspect, yaw, pitch);
            acc = acc + textureSample(pano_cube, pano_sampler, dir).rgb * w;
            wsum = wsum + w;
        }
    }
    return vec4<f32>(acc / wsum, 1.0);
}
"#;

/// Persistent grow-only GPU vertex buffer that reuses VRAM across frames via `queue.write_buffer`,
/// eliminating per-frame `device.create_buffer_init` allocations and driver churn.
impl GpuRenderer {
    pub fn entity_atlas_rect(
        &self,
        key: &str,
    ) -> Option<(rc_assets::EntityAtlasRect, u32, u32)> {
        let world = self.world.as_ref()?;
        let rect = world.entity_atlas_rects.get(key).copied()?;
        Some((rect, world.entity_atlas_width, world.entity_atlas_height))
    }

    /// Zero-stutter GPU hot-upload of a decoded `64x64` player skin RGBA into a pre-reserved
    /// LRU slot inside `entity_atlas_tex` via `queue.write_texture`.
    pub fn upload_player_skin(&mut self, uuid: [u8; 16], rgba_64x64: &[u8]) -> bool {
        if rgba_64x64.len() < 64 * 64 * 4 || self.world.is_none() {
            return false;
        }
        self.pending_dynamic_uploads.enqueue(
            rc_assets::skin_cache::PendingDynamicUpload::Skin {
                uuid,
                rgba: rgba_64x64[..64 * 64 * 4].to_vec(),
            },
        );
        true
    }

    /// Queue a decoded `64x32` player cape RGBA for frame-budgeted GPU upload into `entity_atlas_tex`.
    pub fn upload_player_cape(&mut self, uuid: [u8; 16], rgba_64x32: &[u8]) -> bool {
        if rgba_64x32.len() < 64 * 32 * 4 || self.world.is_none() {
            return false;
        }
        self.pending_dynamic_uploads.enqueue(
            rc_assets::skin_cache::PendingDynamicUpload::Cape {
                uuid,
                rgba: rgba_64x32[..64 * 32 * 4].to_vec(),
            },
        );
        true
    }

    /// Flush up to `MAX_DYNAMIC_UPLOADS_PER_FRAME` (4 items) or `MAX_UPLOAD_BYTES_PER_FRAME` (2 MiB)
    /// of pending dynamic skins, capes, and map canvases per frame to prevent frame-time spikes.
    pub(super) fn flush_budgeted_dynamic_uploads(&mut self) {
        if self.world.is_none() {
            return;
        }
        let mut batch = std::mem::take(&mut self.dynamic_upload_scratch);
        self.pending_dynamic_uploads.drain_budget(
            rc_assets::skin_cache::MAX_DYNAMIC_UPLOADS_PER_FRAME,
            rc_assets::skin_cache::MAX_UPLOAD_BYTES_PER_FRAME,
            &mut batch,
        );
        if let Some(world) = self.world.as_mut() {
            for item in batch.drain(..) {
                match item {
                    rc_assets::skin_cache::PendingDynamicUpload::Skin { uuid, rgba } => {
                        if let Some((rect, evicted_key)) =
                            world.dynamic_skin_pool.allocate_skin(uuid)
                        {
                            if let Some(old_key) = evicted_key {
                                world.entity_atlas_rects.remove(&old_key);
                            }
                            self.gpu.queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &world.entity_atlas_tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d {
                                        x: rect.px_x,
                                        y: rect.px_y,
                                        z: 0,
                                    },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &rgba,
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(64 * 4),
                                    rows_per_image: Some(64),
                                },
                                wgpu::Extent3d {
                                    width: 64,
                                    height: 64,
                                    depth_or_array_layers: 1,
                                },
                            );
                            world
                                .entity_atlas_rects
                                .insert(rc_assets::dynamic_skin_atlas_key(uuid), rect);
                        }
                    }
                    rc_assets::skin_cache::PendingDynamicUpload::Cape { uuid, rgba } => {
                        if let Some((rect, evicted_key)) =
                            world.dynamic_skin_pool.allocate_cape(uuid)
                        {
                            if let Some(old_key) = evicted_key {
                                world.entity_atlas_rects.remove(&old_key);
                            }
                            self.gpu.queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &world.entity_atlas_tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d {
                                        x: rect.px_x,
                                        y: rect.px_y,
                                        z: 0,
                                    },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &rgba,
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(64 * 4),
                                    rows_per_image: Some(32),
                                },
                                wgpu::Extent3d {
                                    width: 64,
                                    height: 32,
                                    depth_or_array_layers: 1,
                                },
                            );
                            world
                                .entity_atlas_rects
                                .insert(rc_assets::dynamic_cape_atlas_key(uuid), rect);
                        }
                    }
                    rc_assets::skin_cache::PendingDynamicUpload::Map { map_id, rgba } => {
                        if let Some((rect, evicted_key)) =
                            world.dynamic_skin_pool.allocate_map(map_id)
                        {
                            if let Some(old_key) = evicted_key {
                                world.entity_atlas_rects.remove(&old_key);
                            }
                            self.gpu.queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &world.entity_atlas_tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d {
                                        x: rect.px_x,
                                        y: rect.px_y,
                                        z: 0,
                                    },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &rgba,
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(128 * 4),
                                    rows_per_image: Some(128),
                                },
                                wgpu::Extent3d {
                                    width: 128,
                                    height: 128,
                                    depth_or_array_layers: 1,
                                },
                            );
                            world
                                .entity_atlas_rects
                                .insert(rc_assets::dynamic_map_atlas_key(map_id), rect);
                        }
                    }
                    rc_assets::skin_cache::PendingDynamicUpload::BannerComposite {
                        key,
                        target,
                        signature,
                        rgba,
                    } => {
                        if let Some((rect, evicted_key)) =
                            world.dynamic_skin_pool.allocate_banner(target, signature)
                        {
                            if let Some(old_key) = evicted_key {
                                world.entity_atlas_rects.remove(&old_key);
                            }
                            self.gpu.queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &world.entity_atlas_tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d {
                                        x: rect.px_x,
                                        y: rect.px_y,
                                        z: 0,
                                    },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &rgba,
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(64 * 4),
                                    rows_per_image: Some(64),
                                },
                                wgpu::Extent3d {
                                    width: 64,
                                    height: 64,
                                    depth_or_array_layers: 1,
                                },
                            );
                            world.entity_atlas_rects.insert(key, rect);
                        }
                    }
                }
            }
        }
        self.dynamic_upload_scratch = batch;
    }

    /// W55: Live hot-swap of an animated item tile (compass, recovery_compass, clock) in the GPU atlas
    /// and CPU extruded-item cache so hotbar, inventory, dropped items, and held items stay in lockstep.
    pub fn copy_atlas_tile_live(&mut self, src_tile: u32, dst_tile: u32) -> bool {
        if src_tile == dst_tile {
            return true;
        }
        let Some(world) = self.world.as_mut() else {
            return false;
        };
        let tile_sz = rc_assets::TILE_SIZE;
        let cols = rc_assets::ATLAS_COLS;
        let sx = (src_tile % cols) * tile_sz;
        let sy = (src_tile / cols) * tile_sz;
        let dx = (dst_tile % cols) * tile_sz;
        let dy = (dst_tile / cols) * tile_sz;
        let aw = world.atlas_width;
        let ah = world.atlas_height;
        if sx + tile_sz > aw || sy + tile_sz > ah || dx + tile_sz > aw || dy + tile_sz > ah {
            return false;
        }
        let mut tile16 = [0u8; (rc_assets::TILE_SIZE * rc_assets::TILE_SIZE * 4) as usize];
        let row_bytes = (tile_sz * 4) as usize;
        for row in 0..tile_sz {
            let s_off = (((sy + row) * aw + sx) * 4) as usize;
            let d_off = (row * tile_sz * 4) as usize;
            if s_off + row_bytes <= world.atlas_rgba.len() {
                tile16[d_off..d_off + row_bytes]
                    .copy_from_slice(&world.atlas_rgba[s_off..s_off + row_bytes]);
            }
        }
        for row in 0..tile_sz {
            let dst_off = (((dy + row) * aw + dx) * 4) as usize;
            let s_off = (row * tile_sz * 4) as usize;
            if dst_off + row_bytes <= world.atlas_rgba.len() {
                world.atlas_rgba[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&tile16[s_off..s_off + row_bytes]);
            }
        }
        world.extruded_item_cache.borrow_mut().remove(&dst_tile);
        let mip_count = world.atlas_tex.mip_level_count();
        upload_atlas_tile_with_mips(
            &self.gpu.queue,
            &world.atlas_tex,
            dst_tile,
            &tile16,
            mip_count,
        );
        true
    }

    /// W69: Upload a decoded `64x64` server list `favicon` PNG into a reserved `4x4` tile slot
    /// at the tail of `world.atlas_tex` via `queue.write_texture`, returning a `TiledGuiSprite`.
    pub fn upload_server_favicon(
        &self,
        server_idx: usize,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> Option<rc_assets::TiledGuiSprite> {
        let world = self.world.as_ref()?;
        if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
            return None;
        }
        let cols = rc_assets::ATLAS_COLS;
        let rows = world.atlas_height / rc_assets::TILE_SIZE;
        let max_tiles = cols * rows;
        let slot = (server_idx % 16) as u32;
        let needed = 16u32; // 4x4 tiles = 64x64 px
        if max_tiles < (slot + 1) * needed {
            return None;
        }
        let base_tile = max_tiles - (slot + 1) * needed;
        let mip_count = world.atlas_tex.mip_level_count();
        let mut tiles = Vec::with_capacity(16);
        for tr in 0..4u32 {
            for tc in 0..4u32 {
                let mut tile16 =
                    [0u8; (rc_assets::TILE_SIZE * rc_assets::TILE_SIZE * 4) as usize];
                for py in 0..16u32 {
                    let dy = tr * 16 + py;
                    let sy = ((dy * h) / 64).min(h - 1);
                    for px in 0..16u32 {
                        let dx = tc * 16 + px;
                        let sx = ((dx * w) / 64).min(w - 1);
                        let s_off = ((sy * w + sx) * 4) as usize;
                        let d_off = ((py * 16 + px) * 4) as usize;
                        tile16[d_off..d_off + 4].copy_from_slice(&rgba[s_off..s_off + 4]);
                    }
                }
                let dst_tile = base_tile + tr * 4 + tc;
                upload_atlas_tile_with_mips(
                    &self.gpu.queue,
                    &world.atlas_tex,
                    dst_tile,
                    &tile16,
                    mip_count,
                );
                tiles.push(dst_tile);
            }
        }
        Some(rc_assets::TiledGuiSprite {
            tiles,
            cols: 4,
            rows: 4,
            width: 64,
            height: 64,
        })
    }

    /// F22 (v102): Composite and enqueue both Banner and Shield `64×64` textures for a shared
    /// `(base_color, banner_patterns)` stack into the live `entity_atlas_tex` LRU pool.
    pub fn ensure_banner_and_shield_cached(
        &mut self,
        spec: &rc_entity_meshes::block_entities::BannerCompositeSpec,
    ) {
        let Some(world) = self.world.as_ref() else {
            return;
        };
        for target in [
            rc_assets::BannerCompositeTarget::Banner,
            rc_assets::BannerCompositeTarget::Shield,
        ] {
            let key = match target {
                rc_assets::BannerCompositeTarget::Banner => &spec.banner_atlas_key,
                rc_assets::BannerCompositeTarget::Shield => &spec.shield_atlas_key,
            };
            if world.entity_atlas_rects.contains_key(key) {
                continue;
            }
            let (sig, full_key, rgba) =
                world
                    .banner_pattern_masks
                    .composite_rgba(target, spec.base_color, &spec.patterns);
            self.pending_dynamic_uploads.enqueue(
                rc_assets::skin_cache::PendingDynamicUpload::BannerComposite {
                    key: full_key,
                    target,
                    signature: sig,
                    rgba,
                },
            );
        }
    }

    /// W54: Dynamic 128×128 RGBA8 MapTextureCache hot-upload into a reserved LRU slot inside `entity_atlas_tex`.
    pub fn upload_map_canvas(&mut self, map_id: i32, rgba_128x128: &[u8]) -> bool {
        if rgba_128x128.len() < 128 * 128 * 4 || self.world.is_none() {
            return false;
        }
        self.pending_dynamic_uploads.enqueue(
            rc_assets::skin_cache::PendingDynamicUpload::Map {
                map_id,
                rgba: rgba_128x128[..128 * 128 * 4].to_vec(),
            },
        );
        true
    }

    /// Incrementally upload any newly rasterized or sheet-loaded glyphs into the 1024x1024 GPU Glyph Atlas.
    pub(super) fn create_gui_icon_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        icon_atlas: &rc_assets::GuiBlockIconAtlas,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let w = icon_atlas.width.max(1);
        let h = icon_atlas.height.max(1);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-gui-block-icon-atlas"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &icon_atlas.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        (tex, view)
    }

    pub(super) fn flush_glyph_atlas_uploads(&mut self) {
        let (full_clear, uploads) = rc_ui::font::drain_glyph_atlas_uploads();
        if full_clear {
            self.pending_glyph_uploads.clear();
            let sz = rc_ui::font::GLYPH_ATLAS_SIZE;
            let zeros = vec![0u8; (sz * sz * 4) as usize];
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.glyph_atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &zeros,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(sz * 4),
                    rows_per_image: Some(sz),
                },
                wgpu::Extent3d {
                    width: sz,
                    height: sz,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.pending_glyph_uploads.extend(uploads);
        let mut budget_bytes = rc_assets::skin_cache::MAX_UPLOAD_BYTES_PER_FRAME;
        let mut uploaded_any = false;
        while let Some(front) = self.pending_glyph_uploads.front() {
            let sz = front.rgba.len();
            if uploaded_any && sz > budget_bytes {
                break;
            }
            let Some(up) = self.pending_glyph_uploads.pop_front() else {
                break;
            };
            if up.width == 0 || up.height == 0 {
                continue;
            }
            budget_bytes = budget_bytes.saturating_sub(sz);
            uploaded_any = true;
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.glyph_atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: up.x,
                        y: up.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &up.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(up.width * 4),
                    rows_per_image: Some(up.height),
                },
                wgpu::Extent3d {
                    width: up.width,
                    height: up.height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Hot-reload server Resource Pack ZIP textures directly into the live GPU block & entity atlases.
    pub fn hot_reload_atlas(&mut self, atlas: &rc_assets::VanillaAtlas) -> bool {
        rc_ui::font::install_vanilla_font_sheets(&atlas.font_sheets);
        let Some(world) = self.world.as_mut() else {
            return false;
        };
        let target_mips = atlas_mip_level_count(atlas.width, atlas.height, 4);
        let mut rebuild_bg = false;
        if atlas.width != world.atlas_width
            || atlas.height != world.atlas_height
            || target_mips != world.atlas_mip_levels
        {
            let (atlas_tex, atlas_view) = create_atlas_texture_and_upload(
                &self.gpu.device,
                &self.gpu.queue,
                atlas,
                target_mips,
            );
            let (atlas_normal_tex, atlas_normal_view) = create_pbr_atlas_texture_and_upload(
                &self.gpu.device,
                &self.gpu.queue,
                "rustcraft-vanilla-atlas-normal",
                atlas.width,
                atlas.height,
                &atlas.normal_rgba,
                &atlas.normal_mip_levels,
                target_mips,
            );
            let (atlas_specular_tex, atlas_specular_view) = create_pbr_atlas_texture_and_upload(
                &self.gpu.device,
                &self.gpu.queue,
                "rustcraft-vanilla-atlas-specular",
                atlas.width,
                atlas.height,
                &atlas.specular_rgba,
                &atlas.specular_mip_levels,
                target_mips,
            );
            world.atlas_tex = atlas_tex;
            world.atlas_view = atlas_view;
            world.atlas_normal_tex = atlas_normal_tex;
            world.atlas_normal_view = atlas_normal_view;
            world.atlas_specular_tex = atlas_specular_tex;
            world.atlas_specular_view = atlas_specular_view;
            world.atlas_width = atlas.width;
            world.atlas_height = atlas.height;
            world.atlas_mip_levels = target_mips;
            rebuild_bg = true;
        } else {
            upload_atlas_all_mips(
                &self.gpu.queue,
                &world.atlas_tex,
                atlas,
                world.atlas_mip_levels,
            );
            upload_pbr_atlas_all_mips(
                &self.gpu.queue,
                &world.atlas_normal_tex,
                atlas.width,
                atlas.height,
                &atlas.normal_rgba,
                &atlas.normal_mip_levels,
                world.atlas_mip_levels,
            );
            upload_pbr_atlas_all_mips(
                &self.gpu.queue,
                &world.atlas_specular_tex,
                atlas.width,
                atlas.height,
                &atlas.specular_rgba,
                &atlas.specular_mip_levels,
                world.atlas_mip_levels,
            );
        }
        self.pending_dynamic_uploads.clear();
        let ea = &atlas.entity_atlas;
        let ea_w = ea.width.max(1);
        let ea_h = ea.height.max(1);
        if ea_w != world.entity_atlas_width || ea_h != world.entity_atlas_height {
            let (entity_atlas_tex, entity_atlas_view) =
                create_entity_atlas_texture_and_upload(&self.gpu.device, &self.gpu.queue, ea);
            world.entity_atlas_tex = entity_atlas_tex;
            world.entity_atlas_view = entity_atlas_view;
            world.entity_atlas_width = ea_w;
            world.entity_atlas_height = ea_h;
            rebuild_bg = true;
        } else {
            upload_entity_atlas(&self.gpu.queue, &world.entity_atlas_tex, ea);
        }
        let gi = &atlas.gui_icon_atlas;
        if gi.width != world.gui_icon_width || gi.height != world.gui_icon_height {
            let (tex, view) = Self::create_gui_icon_texture(&self.gpu.device, &self.gpu.queue, gi);
            world.gui_icon_tex = tex;
            world.gui_icon_view = view;
            world.gui_icon_width = gi.width;
            world.gui_icon_height = gi.height;
            rebuild_bg = true;
        } else {
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &world.gui_icon_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &gi.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(gi.width.max(1) * 4),
                    rows_per_image: Some(gi.height.max(1)),
                },
                wgpu::Extent3d {
                    width: gi.width.max(1),
                    height: gi.height.max(1),
                    depth_or_array_layers: 1,
                },
            );
        }
        rebuild_bg |=
            world
                .env_textures
                .reload(&self.gpu.device, &self.gpu.queue, &atlas.env_textures);
        if rebuild_bg {
            world.shadow_bind_group =
                self.gpu
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rustcraft-shadow-bg"),
                        layout: &world.shadow_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: world.global_uniform_buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&world.atlas_view),
                            },
                        ],
                    });
            world.main_bind_group = self
                .gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rustcraft-main-bg"),
                    layout: &world.main_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: world.global_uniform_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&world.shadow_array_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&world.shadow_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&world.atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&world.entity_atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.sun.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.moon_phases.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.clouds.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.end_sky.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.rain.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.snow.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(
                                &world.env_textures.forcefield.view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 12,
                            resource: wgpu::BindingResource::Sampler(
                                &world.env_textures.sampler_clamp,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 13,
                            resource: wgpu::BindingResource::Sampler(
                                &world.env_textures.sampler_repeat,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 14,
                            resource: wgpu::BindingResource::TextureView(&world.gui_icon_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 15,
                            resource: wgpu::BindingResource::TextureView(&world.atlas_normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 16,
                            resource: wgpu::BindingResource::TextureView(
                                &world.atlas_specular_view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 17,
                            resource: wgpu::BindingResource::TextureView(&world.shadow_color_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 18,
                            resource: wgpu::BindingResource::TextureView(
                                &world.scene_opaque_color_view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 19,
                            resource: wgpu::BindingResource::TextureView(
                                &world.scene_opaque_depth_view,
                            ),
                        },
                    ],
                });
            world.paperdoll_bind_group =
                self.gpu
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rustcraft-paperdoll-bg"),
                        layout: &world.main_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: world.paperdoll_uniform_buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.shadow_array_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&world.shadow_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&world.atlas_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.entity_atlas_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.sun.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.moon_phases.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 7,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.clouds.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 8,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.end_sky.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 9,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.rain.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 10,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.snow.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 11,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.env_textures.forcefield.view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 12,
                                resource: wgpu::BindingResource::Sampler(
                                    &world.env_textures.sampler_clamp,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 13,
                                resource: wgpu::BindingResource::Sampler(
                                    &world.env_textures.sampler_repeat,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 14,
                                resource: wgpu::BindingResource::TextureView(&world.gui_icon_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 15,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.atlas_normal_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 16,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.atlas_specular_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 17,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.shadow_color_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 18,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.scene_opaque_color_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 19,
                                resource: wgpu::BindingResource::TextureView(
                                    &world.scene_opaque_depth_view,
                                ),
                            },
                        ],
                    });
        }
        world.entity_atlas_rects = ea.rects.clone();
        world.particle_defs = atlas.particle_defs.clone();
        world.dynamic_skin_pool = rc_assets::DynamicSkinPool::new(
            ea.dynamic_skin_slots.clone(),
            ea.dynamic_cape_slots.clone(),
            ea.dynamic_map_slots.clone(),
            ea.dynamic_banner_slots.clone(),
        );
        world.banner_pattern_masks = rc_assets::BannerPatternMaskCache::from_entity_atlas(ea);
        world.animated_tiles = atlas.animated_tiles.clone();
        world.last_anim_step = u64::MAX;
        world.atlas_rgba = atlas.rgba.clone();
        world.extruded_item_cache.borrow_mut().clear();
        true
    }

    /// Drive 20 Hz `.mcmeta` animated texture strips (water/lava/fire/portal) into the live GPU atlas,
    /// respecting Video Settings animation toggles (`anim_all`, `anim_water`, `anim_fire`, `anim_portal`).
    pub(super) fn tick_animated_atlas(
        &mut self,
        elapsed_secs: f32,
        video: &rc_config::settings::VideoSettings,
    ) {
        if !video.anim_all {
            return;
        }
        let Some(world) = self.world.as_mut() else {
            return;
        };
        if world.animated_tiles.is_empty() {
            return;
        }
        // Step at 40 Hz (half-tick resolution) so interpolated strips glide smoothly.
        let step = (elapsed_secs.max(0.0) * 40.0) as u64;
        if step == world.last_anim_step {
            return;
        }
        world.last_anim_step = step;
        let tick_20hz = elapsed_secs.max(0.0) * 20.0;
        let tile_sz = rc_assets::TILE_SIZE;
        let mut buf = [0u8; (rc_assets::TILE_SIZE * rc_assets::TILE_SIZE * 4) as usize];
        for strip in &world.animated_tiles {
            if !animated_tile_enabled(strip.kind, video) {
                continue;
            }
            let col = strip.tile_index % ATLAS_COLS;
            let row = strip.tile_index / ATLAS_COLS;
            let x = col * tile_sz;
            let y = row * tile_sz;
            if x + tile_sz > world.atlas_width || y + tile_sz > world.atlas_height {
                continue;
            }
            strip.sample_rgba(tick_20hz, &mut buf);
            upload_atlas_tile_with_mips(
                &self.gpu.queue,
                &world.atlas_tex,
                strip.tile_index,
                &buf,
                world.atlas_mip_levels,
            );
        }
    }

    /// Upload official `panorama_0..5.png` cubemap faces loaded from `assets/minecraft.jar`.
    pub fn set_vanilla_panorama(&mut self, pano: &rc_assets::VanillaPanorama) {
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let size = pano.size;
        let expected_face_bytes = (size as usize)
            .saturating_mul(size as usize)
            .saturating_mul(4);
        if size == 0 || pano.faces.iter().any(|f| f.len() < expected_face_bytes) {
            log::warn!("Skipping malformed vanilla panorama cubemap (size={size})");
            return;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-vanilla-panorama-cube"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Map Mojang panorama_0..5 (0=+Z front, 1=+X right, 2=-Z back, 3=-X left, 4=+Y top, 5=-Y bottom)
        // to WebGPU cubemap layers (+X=0, -X=1, +Y=2, -Y=3, +Z=4, -Z=5).
        let cube_map: [(u32, usize); 6] = [
            (0, 1), // +X <- panorama_1 (right)
            (1, 3), // -X <- panorama_3 (left)
            (2, 4), // +Y <- panorama_4 (top)
            (3, 5), // -Y <- panorama_5 (bottom)
            (4, 0), // +Z <- panorama_0 (front)
            (5, 2), // -Z <- panorama_2 (back)
        ];
        for (layer, face_idx) in cube_map {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &pano.faces[face_idx],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size * 4),
                    rows_per_image: Some(size),
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-panorama-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-panorama-uniform"),
            contents: bytemuck::cast_slice(&[0.0f32, 16.0 / 9.0, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-panorama-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-panorama-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-panorama-shader"),
            source: wgpu::ShaderSource::Wgsl(PANORAMA_WGSL.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-panorama-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rustcraft-panorama-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("panorama_vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("panorama_fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.gpu.config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        self.panorama = Some(PanoramaGpu {
            pipeline,
            bind_group,
            uniform_buf,
        });
        log::info!(
            "[panorama] uploaded official 6-face {}x{} vanilla title panorama",
            size,
            size
        );
    }
}

/// Pure helper checking whether an animated `.mcmeta` tile strip is enabled by `VideoSettings`.
#[inline]
pub fn animated_tile_enabled(
    kind: rc_assets::AnimatedTileKind,
    video: &rc_config::settings::VideoSettings,
) -> bool {
    if !video.anim_all {
        return false;
    }
    match kind {
        rc_assets::AnimatedTileKind::Water => video.anim_water,
        rc_assets::AnimatedTileKind::Fire | rc_assets::AnimatedTileKind::Lava => {
            video.anim_fire
        }
        rc_assets::AnimatedTileKind::Portal => video.anim_portal,
        rc_assets::AnimatedTileKind::Other => true,
    }
}

#[cfg(test)]
mod animated_tile_toggle_tests {
    use super::*;
    use rc_assets::AnimatedTileKind;

    #[test]
    fn animated_tile_toggles_gate_water_fire_portal_and_master_switch() {
        let mut video = rc_config::settings::VideoSettings::default();
        assert!(animated_tile_enabled(AnimatedTileKind::Water, &video));
        assert!(animated_tile_enabled(AnimatedTileKind::Fire, &video));
        assert!(animated_tile_enabled(AnimatedTileKind::Lava, &video));
        assert!(animated_tile_enabled(AnimatedTileKind::Portal, &video));

        video.anim_water = false;
        assert!(!animated_tile_enabled(AnimatedTileKind::Water, &video));
        assert!(animated_tile_enabled(AnimatedTileKind::Fire, &video));

        video.anim_fire = false;
        assert!(!animated_tile_enabled(AnimatedTileKind::Fire, &video));
        assert!(!animated_tile_enabled(AnimatedTileKind::Lava, &video));

        video.anim_portal = false;
        assert!(!animated_tile_enabled(AnimatedTileKind::Portal, &video));

        video.anim_water = true;
        video.anim_all = false;
        assert!(!animated_tile_enabled(AnimatedTileKind::Water, &video));
        assert!(!animated_tile_enabled(AnimatedTileKind::Other, &video));
    }
}
