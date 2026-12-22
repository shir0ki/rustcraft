#!/usr/bin/env bash
# RustCraft Cross-Platform Launcher (macOS & Linux)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"
case "$ARCH" in
  arm64|aarch64) ARCH="aarch64" ;;
  x86_64|amd64)  ARCH="x86_64" ;;
esac

PREBUILT="$ROOT_DIR/bin/${OS}-${ARCH}/rc-app"
TARGET_BIN="$ROOT_DIR/target/release/rc-app"

if [[ -x "$TARGET_BIN" ]]; then
  exec "$TARGET_BIN" "$@"
elif [[ -x "$PREBUILT" ]]; then
  exec "$PREBUILT" "$@"
else
  echo "[RustCraft] Building release binary for ${OS}-${ARCH}..."
  cargo build --release -p rc-app --manifest-path "$ROOT_DIR/Cargo.toml"
  exec "$TARGET_BIN" "$@"
fi
