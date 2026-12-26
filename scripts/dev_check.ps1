param(
    [ValidateSet("fast", "gates")]
    [string]$Mode = "fast",
    [string]$Crate = "rc-audio"
)

$ErrorActionPreference = "Stop"
if (-not $env:CARGO_PROFILE_DEV_DEBUG) { $env:CARGO_PROFILE_DEV_DEBUG = "0" }

if ($Mode -eq "fast") {
    Write-Host "==> Fast check & test for crate: $Crate"
    cargo check -p $Crate --all-targets
    cargo test -p $Crate
    exit 0
}

Write-Host "==> [Gate 1/5] cargo check --workspace --all-targets"
cargo check --workspace --all-targets
Write-Host "==> [Gate 2/5] cargo check -p rc-app --no-default-features --features release-strict --all-targets"
cargo check -p rc-app --no-default-features --features release-strict --all-targets
Write-Host "==> [Gate 3/5] cargo check -p rc-app --features bedrock-experimental --all-targets"
cargo check -p rc-app --features bedrock-experimental --all-targets
Write-Host "==> [Gate 4/5] cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings
Write-Host "==> [Gate 5/5] cargo test --workspace"
cargo test --workspace

$deadCodeHits = Select-String -Path "crates/**/*.rs" -Pattern '#!\[allow\(dead_code\)\]' -ErrorAction SilentlyContinue
if ($deadCodeHits) {
    Write-Error "File-level #![allow(dead_code)] is forbidden."
    exit 1
}
Write-Host "==> ALL 5 GATES & COMPLIANCE PASSED"
