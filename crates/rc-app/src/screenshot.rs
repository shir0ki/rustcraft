//! Pure-Rust PNG screenshot capture (`F2`) with wgpu staging-buffer readback.
//! Zero C dependencies: uses the existing `png` crate in `rc-app` and handles
//! both `Bgra8Unorm*` and `Rgba8Unorm*` swapchain formats plus 256-byte row alignment.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Format a UTC timestamp as `YYYY-MM-DD_HH.MM.SS` without external datetime crates.
pub fn format_screenshot_filename(unix_secs: u64) -> String {
    let secs_of_day = unix_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    format!("{year:04}-{month:02}-{day:02}_{hour:02}.{minute:02}.{second:02}.png")
}

/// Convert a 256-byte-aligned GPU readback buffer into tightly packed RGBA8 pixels.
pub fn unpack_gpu_rgba(
    raw: &[u8],
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    is_bgra: bool,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let stride = padded_bytes_per_row as usize;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_start = y * stride;
        let src_end = src_start + w * 4;
        if src_end > raw.len() {
            break;
        }
        let dst_start = y * w * 4;
        let src_row = &raw[src_start..src_end];
        let dst_row = &mut out[dst_start..dst_start + w * 4];
        if is_bgra {
            for (src_px, dst_px) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = 255;
            }
        } else {
            dst_row.copy_from_slice(src_row);
            for dst_px in dst_row.chunks_exact_mut(4) {
                dst_px[3] = 255;
            }
        }
    }
    out
}

/// Encode tightly packed RGBA8 bytes into a PNG file on disk.
pub fn write_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir screenshots failed: {e}"))?;
    }
    let file = File::create(path).map_err(|e| format!("create png failed: {e}"))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|e| format!("png header failed: {e}"))?;
    png_writer
        .write_image_data(rgba)
        .map_err(|e| format!("png write failed: {e}"))?;
    Ok(())
}

/// Align `bytes_per_row` to `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (256 bytes).
pub fn padded_row_bytes(width: u32) -> u32 {
    let unpadded = width.saturating_mul(4);
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}

/// Save a GPU staging buffer that already received a `copy_texture_to_buffer` command.
pub fn save_staging_buffer_png(
    device: &wgpu::Device,
    staging: &wgpu::Buffer,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    screenshots_dir: &Path,
) -> Result<(String, PathBuf), String> {
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|_| "gpu readback channel closed".to_owned())?
        .map_err(|e| format!("gpu map_async failed: {e:?}"))?;

    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let padded = padded_row_bytes(width);
    let rgba = {
        let mapped = slice.get_mapped_range();
        unpack_gpu_rgba(&mapped, width, height, padded, is_bgra)
    };
    staging.unmap();

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let filename = format_screenshot_filename(now_secs);
    let path = screenshots_dir.join(&filename);
    write_rgba_png(&path, width, height, &rgba)?;
    Ok((filename, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_timestamp_formats_known_epoch() {
        // 2026-12-21 00:00:00 UTC = 1797811200
        assert_eq!(format_screenshot_filename(0), "1970-01-01_00.00.00.png");
        assert_eq!(
            format_screenshot_filename(1_797_811_200),
            "2026-12-21_00.00.00.png"
        );
    }

    #[test]
    fn unpack_bgra_strips_padding_and_swizzles() {
        let mut raw = vec![0u8; 256 * 2];
        // Pixel (0, 0) in BGRA: B=10, G=20, R=30, A=128
        raw[0..4].copy_from_slice(&[10, 20, 30, 128]);
        // Pixel (0, 1) in BGRA: B=40, G=50, R=60, A=0
        raw[256..260].copy_from_slice(&[40, 50, 60, 0]);
        let rgba = unpack_gpu_rgba(&raw, 1, 2, 256, true);
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 255]);
    }
}
