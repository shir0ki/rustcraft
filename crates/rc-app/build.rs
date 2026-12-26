//! Compile-time Windows `.exe` isometric grass-block icon generator (clean-room procedural RGBA -> `.ico` -> `.res`).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico_path = out_dir.join("rustcraft_grass.ico");
    let rc_path = out_dir.join("rustcraft_grass.rc");
    let obj_path = out_dir.join("rustcraft_grass.o");

    let ico_bytes = build_ico_32x32();
    if fs::write(&ico_path, ico_bytes).is_err() {
        return;
    }
    let rc_content = "1 ICON \"rustcraft_grass.ico\"\n";
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let res_path = out_dir.join("rustcraft_grass.res");
        let compiled = Command::new("rc.exe")
            .current_dir(&out_dir)
            .args(["/nologo", "/fo", "rustcraft_grass.res", "rustcraft_grass.rc"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || Command::new("llvm-rc")
                .current_dir(&out_dir)
                .args(["/fo", "rustcraft_grass.res", "rustcraft_grass.rc"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
        if compiled && res_path.is_file() {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
        return;
    }

    // GNU / MinGW toolchain: try windres, then llvm-windres
    let compiled = Command::new("windres")
        .current_dir(&out_dir)
        .args(["rustcraft_grass.rc", "-O", "coff", "-o", "rustcraft_grass.o"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || Command::new("llvm-windres")
            .current_dir(&out_dir)
            .args(["rustcraft_grass.rc", "-O", "coff", "-o", "rustcraft_grass.o"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

    if compiled && obj_path.is_file() {
        println!("cargo:rustc-link-arg={}", obj_path.display());
    }
}

/// Procedurally render a crisp 32x32 isometric grass block icon as a 32-bit BGRA Windows `.ico`.
fn build_ico_32x32() -> Vec<u8> {
    const W: usize = 32;
    const H: usize = 32;
    let rgba = render_isometric_grass_rgba(W, H);

    // BMP DIB payload (40-byte BITMAPINFOHEADER + 32*32*4 BGRA bottom-up + 32*4 AND mask)
    let mut dib = Vec::with_capacity(40 + W * H * 4 + H * 4);
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&(W as i32).to_le_bytes()); // biWidth
    dib.extend_from_slice(&((H * 2) as i32).to_le_bytes()); // biHeight (color + mask)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    dib.extend_from_slice(&((W * H * 4) as u32).to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA pixels
    for y in (0..H).rev() {
        for x in 0..W {
            let i = (y * W + x) * 4;
            dib.push(rgba[i + 2]);
            dib.push(rgba[i + 1]);
            dib.push(rgba[i]);
            dib.push(rgba[i + 3]);
        }
    }
    // 1-bpp AND mask (32 bits = 4 bytes per row, 0 = use alpha channel)
    dib.resize(dib.len() + H * 4, 0u8);

    // ICONDIR (6 bytes) + ICONDIRENTRY (16 bytes) + DIB
    let mut ico = Vec::with_capacity(22 + dib.len());
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    ico.extend_from_slice(&1u16.to_le_bytes()); // count = 1
    ico.push(W as u8);
    ico.push(H as u8);
    ico.push(0); // color count
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
    ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // offset
    ico.extend_from_slice(&dib);
    ico
}

fn hash2(x: i32, y: i32) -> u32 {
    let mut v = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    v = (v ^ (v >> 13)).wrapping_mul(1274126177);
    v ^ (v >> 16)
}

fn render_isometric_grass_rgba(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let cx = (w as f32) * 0.5;
    let cy = (h as f32) * 0.5;
    let half_w = (w as f32) * 0.44;
    let half_h = half_w * 0.52;
    let side_h = half_w * 0.96;

    for py in 0..h {
        for px in 0..w {
            let x = px as f32 + 0.5 - cx;
            let y = py as f32 + 0.5 - (cy - side_h * 0.48);

            // Top diamond: |x|/half_w + |(y - half_h)|/half_h <= 1
            let ty = y - half_h;
            let top_d = x.abs() / half_w + ty.abs() / half_h;
            if top_d <= 1.0 {
                let u = ((x / half_w + ty / half_h) * 0.5 + 0.5).clamp(0.0, 0.999);
                let v = ((ty / half_h - x / half_w) * 0.5 + 0.5).clamp(0.0, 0.999);
                let tx = (u * 8.0) as i32;
                let tz = (v * 8.0) as i32;
                let n = (hash2(tx, tz) & 31) as i32 - 16;
                let r = (106 + n).clamp(72, 142) as u8;
                let g = (176 + n).clamp(138, 212) as u8;
                let b = (62 + n / 2).clamp(40, 88) as u8;
                let i = (py * w + px) * 4;
                out[i..i + 4].copy_from_slice(&[r, g, b, 255]);
                continue;
            }

            // Left & right isometric faces
            if x.abs() <= half_w {
                let is_left = x < 0.0;
                let fx = x.abs() / half_w; // 0 at center ridge, 1 at outer edge
                let top_edge = half_h * (2.0 - fx);
                let bot_edge = top_edge + side_h;
                if y >= top_edge && y <= bot_edge {
                    let v = ((y - top_edge) / side_h).clamp(0.0, 0.999);
                    let tx = (fx * 8.0) as i32;
                    let ty_px = (v * 8.0) as i32;
                    let overhang = 0.22 + ((hash2(tx + if is_left { 11 } else { 29 }, 3) & 7) as f32) * 0.025;
                    let shade = if is_left { 0.84_f32 } else { 0.66_f32 };
                    let n = (hash2(tx + if is_left { 0 } else { 17 }, ty_px) & 31) as i32 - 16;
                    let (br, bg, bb) = if v < overhang {
                        (
                            (96 + n).clamp(64, 132) as f32,
                            (164 + n).clamp(124, 198) as f32,
                            (54 + n / 2).clamp(36, 78) as f32,
                        )
                    } else {
                        (
                            (134 + n).clamp(92, 166) as f32,
                            (96 + n).clamp(64, 124) as f32,
                            (67 + n / 2).clamp(44, 92) as f32,
                        )
                    };
                    let i = (py * w + px) * 4;
                    out[i] = (br * shade) as u8;
                    out[i + 1] = (bg * shade) as u8;
                    out[i + 2] = (bb * shade) as u8;
                    out[i + 3] = 255;
                }
            }
        }
    }
    out
}
