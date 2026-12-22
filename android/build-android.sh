#!/usr/bin/env bash
set -euo pipefail

# RustCraft Android APK Build Helper (ARM64 / ARMv7)
# Prerequisites:
#   1. rustup target add aarch64-linux-android
#   2. cargo install cargo-apk
#   3. Set ANDROID_HOME and ANDROID_NDK_HOME

echo "=== Building RustCraft Android APK (aarch64-linux-android) ==="
cargo apk build --release -p rc-app --target aarch64-linux-android
echo "APK built under: target/release/apk/rc-app.apk"
echo "Install via ADB: adb install -r target/release/apk/rc-app.apk"
