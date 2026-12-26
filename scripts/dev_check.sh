#!/usr/bin/env bash
set -euo pipefail

# RustCraft local dev & 5-gate verification script
# Usage:
#   ./scripts/dev_check.sh fast [crate_name]   # Fast check + unit tests (<10s)
#   ./scripts/dev_check.sh gates               # Full 5 Cargo quality gates + compliance

MODE="${1:-fast}"
CRATE="${2:-rc-audio}"

export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"

if [[ "$MODE" == "fast" ]]; then
  echo "==> Fast check & test for crate: ${CRATE}"
  cargo check -p "${CRATE}" --all-targets
  cargo test -p "${CRATE}"
  exit 0
fi

if [[ "$MODE" == "gates" ]]; then
  echo "==> [Gate 1/5] cargo check --workspace --all-targets"
  cargo check --workspace --all-targets
  echo "==> [Gate 2/5] cargo check -p rc-app --no-default-features --features release-strict --all-targets"
  cargo check -p rc-app --no-default-features --features release-strict --all-targets
  echo "==> [Gate 3/5] cargo check -p rc-app --features bedrock-experimental --all-targets"
  cargo check -p rc-app --features bedrock-experimental --all-targets
  echo "==> [Gate 4/5] cargo clippy --workspace --all-targets -- -D warnings"
  cargo clippy --workspace --all-targets -- -D warnings
  echo "==> [Gate 5/5] cargo test --workspace"
  cargo test --workspace
  echo "==> [Compliance] Zero file-level #![allow(dead_code)] check"
  if grep -rn '#!\[allow(dead_code)\]' crates/; then
    echo "ERROR: File-level #![allow(dead_code)] is forbidden." >&2
    exit 1
  fi
  echo "==> ALL 5 GATES & COMPLIANCE PASSED"
  exit 0
fi

echo "Unknown mode: ${MODE}. Use 'fast [crate]' or 'gates'." >&2
exit 2
