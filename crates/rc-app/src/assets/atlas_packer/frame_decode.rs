//! PNG tile frame decoding and atlas blitting helpers.

use png::{ColorType, Decoder, Transformations};

use crate::assets::{ATLAS_COLS, TILE_SIZE};

pub(crate) fn decode_all_16x16_frames(
    png_bytes: &[u8],
    center_crop_16: bool,
) -> Option<Vec<[u8; (TILE_SIZE * TILE_SIZE * 4) as usize]>> {
    const MAX_FRAME_PNG_BUF_BYTES: usize = 64 * 1024 * 1024;
    let mut decoder = Decoder::new_with_limits(
        png_bytes,
        png::Limits {
            bytes: MAX_FRAME_PNG_BUF_BYTES,
        },
    );
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_FRAME_PNG_BUF_BYTES {
        return None;
    }
    let mut buf = vec![0u8; out_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 {
        return None;
    }

    let channels = match info.color_type {
        ColorType::Rgba => 4,
        ColorType::Rgb => 3,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Grayscale => 1,
        ColorType::Indexed => return None,
    };

    let expected = w.checked_mul(h)?.checked_mul(channels)?;
    if bytes.len() < expected {
        return None;
    }

    // Vertical animated strips (e.g. water_still 16x512 -> 32 frames, water_flow 32x1024 -> 32 frames). Cap at 64 frames.
    let frame_h = w.min(h);
    let frame_count = (h / frame_h).clamp(1, 64);
    let use_center_crop =
        center_crop_16 && w >= TILE_SIZE as usize * 2 && frame_h >= TILE_SIZE as usize * 2;
    let crop_x0 = (w.saturating_sub(TILE_SIZE as usize)) / 2;
    let crop_y0 = (frame_h.saturating_sub(TILE_SIZE as usize)) / 2;
    let mut frames = Vec::with_capacity(frame_count);
    for f in 0..frame_count {
        let y_off = f * frame_h;
        let mut out = [255u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        for ty in 0..TILE_SIZE as usize {
            let sy = if use_center_crop {
                y_off + crop_y0 + ty
            } else {
                y_off + (ty * frame_h) / TILE_SIZE as usize
            };
            for tx in 0..TILE_SIZE as usize {
                let sx = if use_center_crop {
                    crop_x0 + tx
                } else {
                    (tx * w) / TILE_SIZE as usize
                };
                let src = sy.checked_mul(w)?.checked_add(sx)?.checked_mul(channels)?;
                if src.checked_add(channels)? > bytes.len() {
                    return None;
                }
                let dst = (ty * TILE_SIZE as usize + tx) * 4;
                match info.color_type {
                    ColorType::Rgba => {
                        out[dst..dst + 4].copy_from_slice(&bytes[src..src + 4]);
                    }
                    ColorType::Rgb => {
                        out[dst..dst + 3].copy_from_slice(&bytes[src..src + 3]);
                        out[dst + 3] = 255;
                    }
                    ColorType::GrayscaleAlpha => {
                        let g = bytes[src];
                        out[dst] = g;
                        out[dst + 1] = g;
                        out[dst + 2] = g;
                        out[dst + 3] = bytes[src + 1];
                    }
                    ColorType::Grayscale => {
                        let g = bytes[src];
                        out[dst] = g;
                        out[dst + 1] = g;
                        out[dst + 2] = g;
                        out[dst + 3] = 255;
                    }
                    ColorType::Indexed => return None,
                }
            }
        }
        frames.push(out);
    }
    Some(frames)
}

pub(crate) fn blit_tile(
    atlas: &mut [u8],
    atlas_width: u32,
    tile_index: u32,
    tile: &[u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
) {
    let col = tile_index % ATLAS_COLS;
    let row = tile_index / ATLAS_COLS;
    let dst_x = col * TILE_SIZE;
    let dst_y = row * TILE_SIZE;
    for y in 0..TILE_SIZE {
        let src_off = (y * TILE_SIZE * 4) as usize;
        let dst_off = (((dst_y + y) * atlas_width + dst_x) * 4) as usize;
        let row_bytes = (TILE_SIZE * 4) as usize;
        atlas[dst_off..dst_off + row_bytes].copy_from_slice(&tile[src_off..src_off + row_bytes]);
    }
}
