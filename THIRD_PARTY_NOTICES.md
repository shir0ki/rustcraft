# Third-Party Notices & Public Specification References

RustCraft (`0.2.0-alpha.1`) is licensed under the **GNU General Public License v3.0 only (`GPL-3.0-only`)**. See `LICENSE` for the full license text.

> **Disclaimer**: Not an official Minecraft product. Not approved by or associated with Mojang Synergies AB or Microsoft Corporation. This repository contains zero Mojang game assets, zero decompiled source code, and zero copyrighted third-party shader packs or mods. Users must supply their own legally obtained assets at runtime.

---

## 1. Direct Rust Crate Dependencies

All direct third-party crates listed below are used under their respective permissive open-source licenses, which are compatible with `GPL-3.0-only`:

| Crate | Version | SPDX License | Upstream Repository |
| :--- | :--- | :--- | :--- |
| `base64` | 0.22.1 | `MIT OR Apache-2.0` | https://github.com/marshallpierce/rust-base64 |
| `bytemuck` | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | https://github.com/Lokathor/bytemuck |
| `bytes` | 1.12.2 | `MIT` | https://github.com/tokio-rs/bytes |
| `egui` | 0.31.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui |
| `egui-wgpu` | 0.31.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui |
| `egui-winit` | 0.31.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui |
| `flate2` | 1.1.11 | `MIT OR Apache-2.0` | https://github.com/rust-lang/flate2-rs |
| `fontdue` | 0.9.5 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/mooman219/fontdue |
| `glam` | 0.29.3 | `MIT OR Apache-2.0` | https://github.com/bitshifter/glam-rs |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | https://github.com/rust-lang/log |
| `naga` | 24.0.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| `png` | 0.17.16 | `MIT OR Apache-2.0` | https://github.com/image-rs/image-png |
| `pollster` | 0.4.0 | `Apache-2.0 OR MIT` | https://github.com/zesterer/pollster |
| `rayon` | 1.12.0 | `MIT OR Apache-2.0` | https://github.com/rayon-rs/rayon |
| `rodio` | 0.20.1 | `MIT OR Apache-2.0` | https://github.com/RustAudio/rodio |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | https://github.com/serde-rs/json |
| `tokio` | 1.55.0 | `MIT` | https://github.com/tokio-rs/tokio |
| `ureq` | 2.12.1 | `MIT OR Apache-2.0` | https://github.com/algesten/ureq |
| `wgpu` | 24.0.5 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| `winit` | 0.30.13 | `Apache-2.0` | https://github.com/rust-windowing/winit |
| `zip` | 2.6.1 | `MIT` | https://github.com/zip-rs/zip2 |

### Optional / Platform-Specific Dependencies

- `android-activity` (`MIT OR Apache-2.0`) — Android target lifecycle integration (`target_os = "android"`).
- `p384` (`Apache-2.0 OR MIT`), `rand` (`MIT OR Apache-2.0`), `webrtc` (`MIT OR Apache-2.0`) — optional experimental protocol features (`bedrock-experimental`).

Transitive dependency licenses are resolved via `Cargo.lock` and may be audited locally with `cargo metadata --format-version 1`.

---

## 2. Public Specifications & Clean-Room References

RustCraft is a clean-room Rust implementation informed solely by public technical specifications and open community documentation:

1. **W3C WebGPU & WGSL Specifications** — GPU rendering pipelines, bind groups, compute shaders, and WGSL validation semantics (`https://www.w3.org/TR/webgpu/`, `https://www.w3.org/TR/WGSL/`).
2. **Khronos OpenGL / GLSL 4.50–4.60 Core Specifications** — GLSL syntax and built-in semantics referenced by `rc-shader-compat` for static preflight, safe translation, and explicit downgrade/fallback reporting.
3. **Public Minecraft: Java Edition Network & Data Format Documentation** — Wire framing (VarInt, zlib compression, AES/CFB8 encryption), NBT binary format, Anvil region storage, blockstate/model JSON schemas, and protocol `779` (26.4.1) packet layouts documented by the open community.
4. **OAuth 2.0 Device Authorization Grant (RFC 8628)** — Standards-based device-code authentication flow (`rc-auth`). RustCraft ships with `dev-offline` enabled by default and does not embed, extract, or scan any official or third-party launcher Client IDs or account tokens.
5. **Open Shader Pack Pipeline Conventions** — Community-documented multi-pass shader pack file layout (`shaders.properties`, `gbuffers_*`, `composite*`, `final`) used strictly for compatibility preflight and safe fallback without impersonating any third-party mod or shader pack trademark.
