//! GPU (`wgpu`) screenshot readback staging & background PNG encoding.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use rc_platform::capture::{
    diagnostics_dir, format_diag_screenshot_filename, format_screenshot_filename,
    linear_u8_to_srgb_u8, unpack_gpu_rgba, write_diagnostic_snapshot_png, write_rgba_png,
};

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

#[cfg(test)]
mod gpu_tests {
    use super::*;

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
