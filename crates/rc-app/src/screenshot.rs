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

/// F33: Exact IEC 61966-2-1 linear `[0..=255]` to sRGB `[0..=255]` transfer function.
/// Applied only when reading back from a non-sRGB swapchain format (`Rgba8Unorm` / `Bgra8Unorm`)
/// so saved PNGs preserve accurate sRGB brightness and color fidelity.
#[inline]
pub fn linear_u8_to_srgb_u8(v: u8) -> u8 {
    let x = (v as f32) / 255.0;
    let s = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Convert a 256-byte-aligned GPU readback buffer into tightly packed sRGB RGBA8 pixels
/// according to the swapchain `wgpu::TextureFormat` (swizzling BGRA and encoding linear->sRGB
/// when the swapchain format is non-sRGB).
pub fn unpack_gpu_rgba_for_format(
    raw: &[u8],
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    format: wgpu::TextureFormat,
) -> Vec<u8> {
    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let mut rgba = unpack_gpu_rgba(raw, width, height, padded_bytes_per_row, is_bgra);
    if !format.is_srgb() {
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = linear_u8_to_srgb_u8(i as u8);
        }
        for px in rgba.chunks_exact_mut(4) {
            px[0] = lut[px[0] as usize];
            px[1] = lut[px[1] as usize];
            px[2] = lut[px[2] as usize];
        }
    }
    rgba
}

/// Encode tightly packed RGBA8 bytes into a PNG file on disk.
pub fn write_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir screenshots failed: {e}"))?;
    }
    let file = File::create(path).map_err(|e| format!("create png failed: {e}"))?;
    let writer = BufWriter::new(file);
    if width == 0 || height == 0 {
        return Err("cannot encode 0x0 screenshot PNG".to_owned());
    }
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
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

    let padded = padded_row_bytes(width);
    let rgba = {
        let mapped = slice.get_mapped_range();
        unpack_gpu_rgba_for_format(&mapped, width, height, padded, format)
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

/// N47 (v216): Asynchronous GPU staging readback handle; avoids blocking the main render thread.
pub struct InFlightScreenshot {
    staging: wgpu::Buffer,
    mapped_rx: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    dir: PathBuf,
}

impl InFlightScreenshot {
    /// Start an asynchronous `map_async(Read)` immediately after `queue.submit` (<0.1ms on main thread).
    pub fn begin(
        staging: wgpu::Buffer,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        dir: PathBuf,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
        Self {
            staging,
            mapped_rx: rx,
            width,
            height,
            format,
            dir,
        }
    }

    /// Non-blocking poll: once the GPU finishes copying, quickly copies the mapped staging bytes
    /// and offloads BGRA->RGBA swizzle + PNG compression to a detached background worker thread.
    pub fn try_dispatch_background(
        self,
        result_tx: &std::sync::mpsc::Sender<Result<PathBuf, String>>,
    ) -> Result<(), Self> {
        match self.mapped_rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => Err(self),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let _ = result_tx.send(Err("screenshot GPU readback channel closed".to_owned()));
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = result_tx.send(Err(format!("screenshot map_async failed: {e:?}")));
                Ok(())
            }
            Ok(Ok(())) => {
                let raw_bytes = {
                    let mapped = self.staging.slice(..).get_mapped_range();
                    mapped.to_vec()
                };
                self.staging.unmap();
                let width = self.width;
                let height = self.height;
                let format = self.format;
                let dir = self.dir;
                let tx = result_tx.clone();
                if width == 0 || height == 0 {
                    let _ = tx.send(Err("skipped 0x0 screenshot frame".to_owned()));
                    return Ok(());
                }
                let spawn_tx = result_tx.clone();
                if let Err(err) = std::thread::Builder::new()
                    .name("rc-screenshot-png".to_owned())
                    .spawn(move || {
                        let padded = padded_row_bytes(width);
                        let rgba =
                            unpack_gpu_rgba_for_format(&raw_bytes, width, height, padded, format);
                        let now_secs = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let filename = format_screenshot_filename(now_secs);
                        let path = dir.join(&filename);
                        match write_rgba_png(&path, width, height, &rgba) {
                            Ok(()) => {
                                let _ = tx.send(Ok(path));
                            }
                            Err(e) => {
                                log::warn!("[screenshot] PNG write failed: {e}");
                                let _ = tx.send(Err(e));
                            }
                        }
                    })
                {
                    let msg = format!("failed to spawn screenshot PNG encoder thread: {err}");
                    log::warn!("[screenshot] {msg}");
                    let _ = spawn_tx.send(Err(msg));
                }
                Ok(())
            }
        }
    }
}

/// F38 (v118): Canonical diagnostics output directory `<base_dir>/diagnostics`.
pub fn diagnostics_dir(base_dir: &Path) -> PathBuf {
    base_dir.join("diagnostics")
}

/// F38 (v118): Format a diagnostic screenshot filename `diag_YYYY-MM-DD_HH.MM.SS.png`.
pub fn format_diag_screenshot_filename(unix_secs: u64) -> String {
    format!("diag_{}", format_screenshot_filename(unix_secs))
}

/// F38 (v118): Save a diagnostic PNG snapshot into `<diag_dir>/diag_<timestamp>.png`.
/// Used by `--dump-diag` in headless mode (when no live swapchain frame is active) or when
/// an explicit RGBA buffer is provided; guarantees sRGB PNG output.
pub fn write_diagnostic_snapshot_png(
    diag_dir: &Path,
    width: u32,
    height: u32,
    rgba_override: Option<&[u8]>,
) -> Result<PathBuf, String> {
    let w = width.max(64);
    let h = height.max(64);
    let expected = (w as usize) * (h as usize) * 4;
    let buf: Vec<u8> = match rgba_override {
        Some(bytes) if bytes.len() == expected => bytes.to_vec(),
        _ => {
            let mut img = vec![0u8; expected];
            for y in 0..h {
                for x in 0..w {
                    let idx = ((y * w + x) * 4) as usize;
                    let checker = ((x / 16) ^ (y / 16)) & 1 == 0;
                    img[idx] = if checker { 28 } else { 38 };
                    img[idx + 1] = if checker { 32 } else { 44 };
                    img[idx + 2] = if checker { 42 } else { 58 };
                    img[idx + 3] = 255;
                }
            }
            img
        }
    };
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = diag_dir.join(format_diag_screenshot_filename(now_secs));
    write_rgba_png(&path, w, h, &buf)?;
    Ok(path)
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

    #[test]
    fn unpack_format_preserves_srgb_and_converts_linear_unorm() {
        let mut raw = vec![0u8; 256];
        // Mid-gray linear value ~0.5 -> 128 in UNORM; in sRGB ~188.
        raw[0..4].copy_from_slice(&[128, 128, 128, 255]);
        let srgb_pass =
            unpack_gpu_rgba_for_format(&raw, 1, 1, 256, wgpu::TextureFormat::Bgra8UnormSrgb);
        assert_eq!(srgb_pass, vec![128, 128, 128, 255]);
        let unorm_conv =
            unpack_gpu_rgba_for_format(&raw, 1, 1, 256, wgpu::TextureFormat::Bgra8Unorm);
        assert!(
            unorm_conv[0] >= 186 && unorm_conv[0] <= 190,
            "expected sRGB ~188, got {}",
            unorm_conv[0]
        );
        assert_eq!(unorm_conv[3], 255);
    }

    #[test]
    fn diagnostic_snapshot_png_writes_valid_png_file() {
        let dir = std::env::temp_dir().join(format!("rc_f38_shot_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let diag_dir = diagnostics_dir(&dir);
        let path = write_diagnostic_snapshot_png(&diag_dir, 64, 64, None).unwrap();
        assert!(path.exists());
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
