$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ReleaseExe = Join-Path $Root "target\release\rc-app.exe"
$PrebuiltExe = Join-Path $Root "bin\windows-x86_64\rc-app.exe"
$LegacyPrebuilt = Join-Path $Root "bin\rc-app.exe"

if (Test-Path $ReleaseExe) {
    & $ReleaseExe @args
    exit $LASTEXITCODE
}
if (Test-Path $PrebuiltExe) {
    & $PrebuiltExe @args
    exit $LASTEXITCODE
}
if (Test-Path $LegacyPrebuilt) {
    & $LegacyPrebuilt @args
    exit $LASTEXITCODE
}

if (Test-Path "$env:LOCALAPPDATA\rustcraft-tools\mingw64\bin") {
    $env:PATH = "$env:LOCALAPPDATA\rustcraft-tools\mingw64\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
}
cargo build --release -p rc-app --manifest-path (Join-Path $Root "Cargo.toml")
& $ReleaseExe @args
