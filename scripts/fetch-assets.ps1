<#
.SYNOPSIS
    Fetch official Minecraft: Java Edition client assets directly from Mojang's
    public version manifest into the local (gitignored) `assets/` directory.

.DESCRIPTION
    NOTICE: RustCraft does NOT redistribute any Mojang copyrighted files.
    This helper script is strictly intended for users who legally own
    Minecraft: Java Edition (or prefer populating a local `assets/` directory
    rather than reusing an existing `.minecraft` installation).

    Downloading `server.jar` is disabled by default and requires explicitly
    passing BOTH `-IncludeServer` and `-AcceptMinecraftEula`.

.EXAMPLE
    .\scripts\fetch-assets.ps1
    .\scripts\fetch-assets.ps1 -Version 26.4.1 -WithAudio
    .\scripts\fetch-assets.ps1 -IncludeServer -AcceptMinecraftEula
#>
param(
    [string]$Version = "latest",
    [string]$OutDir = "",
    [switch]$WithAudio,
    [switch]$IncludeServer,
    [switch]$AcceptMinecraftEula
)

$ErrorActionPreference = "Stop"

Write-Host "========================================================================" -ForegroundColor Yellow
Write-Host " [NOTICE] Official Minecraft: Java Edition Ownership & EULA Reminder" -ForegroundColor Yellow
Write-Host " RustCraft is an independent MIT-licensed client and does NOT bundle" -ForegroundColor Yellow
Write-Host " Mojang assets. Only run this script if you legally own Minecraft:" -ForegroundColor Yellow
Write-Host " Java Edition and agree to the Minecraft EULA (https://aka.ms/MinecraftEULA)." -ForegroundColor Yellow
Write-Host " Tip: If the official launcher is already installed, RustCraft can" -ForegroundColor Yellow
Write-Host " read your local .minecraft directory read-only with zero downloads." -ForegroundColor Yellow
Write-Host "========================================================================" -ForegroundColor Yellow

if ($IncludeServer -and -not $AcceptMinecraftEula) {
    throw "Downloading server.jar requires explicitly passing -AcceptMinecraftEula to confirm acceptance of https://aka.ms/MinecraftEULA."
}

$RepoRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $RepoRoot "assets"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$ManifestUrl = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
Write-Host "[assets] Fetching official version manifest..." -ForegroundColor Cyan
$manifest = Invoke-RestMethod -Uri $ManifestUrl -UseBasicParsing

$targetId = if ($Version -eq "latest") { $manifest.latest.release } else { $Version }
$entry = $manifest.versions | Where-Object { $_.id -eq $targetId } | Select-Object -First 1
if (-not $entry) {
    throw "Version '$targetId' not found in official Mojang manifest."
}

Write-Host "[assets] Resolving version $targetId..." -ForegroundColor Cyan
$verMeta = Invoke-RestMethod -Uri $entry.url -UseBasicParsing
$clientInfo = $verMeta.downloads.client
$jarPath = Join-Path $OutDir "minecraft.jar"

$needDownload = $true
if (Test-Path $jarPath) {
    $existingHash = (Get-FileHash -Algorithm SHA1 -LiteralPath $jarPath).Hash.ToLowerInvariant()
    if ($existingHash -eq $clientInfo.sha1.ToLowerInvariant()) {
        Write-Host "[assets] minecraft.jar already up to date (SHA-1 verified)." -ForegroundColor Green
        $needDownload = $false
    }
}

if ($needDownload) {
    $sizeMb = [math]::Round($clientInfo.size / 1MB, 1)
    Write-Host "[assets] Downloading client JAR ($sizeMb MB) -> $jarPath" -ForegroundColor Cyan
    $tmpJar = "$jarPath.part"
    Invoke-WebRequest -Uri $clientInfo.url -OutFile $tmpJar -UseBasicParsing
    $dlHash = (Get-FileHash -Algorithm SHA1 -LiteralPath $tmpJar).Hash.ToLowerInvariant()
    if ($dlHash -ne $clientInfo.sha1.ToLowerInvariant()) {
        Remove-Item -Force $tmpJar -ErrorAction SilentlyContinue
        throw "SHA-1 mismatch for minecraft.jar (expected $($clientInfo.sha1), got $dlHash)"
    }
    Move-Item -Force $tmpJar $jarPath
    Write-Host "[assets] Verified minecraft.jar ($sizeMb MB)." -ForegroundColor Green
}

if ($IncludeServer -and $AcceptMinecraftEula) {
    $serverInfo = $verMeta.downloads.server
    if ($serverInfo) {
        $serverDir = Join-Path $OutDir "server"
        New-Item -ItemType Directory -Force -Path $serverDir | Out-Null
        $serverJarPath = Join-Path $serverDir "server.jar"
        $needServer = $true
        if (Test-Path $serverJarPath) {
            $existingSrvHash = (Get-FileHash -Algorithm SHA1 -LiteralPath $serverJarPath).Hash.ToLowerInvariant()
            if ($existingSrvHash -eq $serverInfo.sha1.ToLowerInvariant()) {
                Write-Host "[assets] server/server.jar already up to date (SHA-1 verified)." -ForegroundColor Green
                $needServer = $false
            }
        }
        if ($needServer) {
            $srvMb = [math]::Round($serverInfo.size / 1MB, 1)
            Write-Host "[assets] Downloading Java server JAR ($srvMb MB) -> $serverJarPath" -ForegroundColor Cyan
            $tmpSrv = "$serverJarPath.part"
            Invoke-WebRequest -Uri $serverInfo.url -OutFile $tmpSrv -UseBasicParsing
            $dlSrvHash = (Get-FileHash -Algorithm SHA1 -LiteralPath $tmpSrv).Hash.ToLowerInvariant()
            if ($dlSrvHash -ne $serverInfo.sha1.ToLowerInvariant()) {
                Remove-Item -Force $tmpSrv -ErrorAction SilentlyContinue
                throw "SHA-1 mismatch for server.jar (expected $($serverInfo.sha1), got $dlSrvHash)"
            }
            Move-Item -Force $tmpSrv $serverJarPath
            Write-Host "[assets] Verified server/server.jar ($srvMb MB)." -ForegroundColor Green
        }
    }
} else {
    Write-Host "[assets] Skipping server.jar (pass -IncludeServer -AcceptMinecraftEula to opt in)." -ForegroundColor DarkGray
}

if ($WithAudio) {
    $idxDir = Join-Path $OutDir "indexes"
    $objDir = Join-Path $OutDir "objects"
    New-Item -ItemType Directory -Force -Path $idxDir, $objDir | Out-Null

    $idxInfo = $verMeta.assetIndex
    $idxPath = Join-Path $idxDir "$($idxInfo.id).json"
    Write-Host "[assets] Fetching asset index $($idxInfo.id)..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $idxInfo.url -OutFile $idxPath -UseBasicParsing
    $indexJson = Get-Content -LiteralPath $idxPath -Raw | ConvertFrom-Json

    $audioEntries = @()
    foreach ($prop in $indexJson.objects.PSObject.Properties) {
        if ($prop.Name -like "minecraft/sounds/*.ogg") {
            $audioEntries += [PSCustomObject]@{
                Name = $prop.Name
                Hash = $prop.Value.hash
                Size = $prop.Value.size
            }
        }
    }

    $total = $audioEntries.Count
    $done = 0
    $skipped = 0
    Write-Host "[assets] Syncing $total vanilla OGG audio files..." -ForegroundColor Cyan
    foreach ($item in $audioEntries) {
        $done++
        $prefix = $item.Hash.Substring(0, 2)
        $subDir = Join-Path $objDir $prefix
        $dest = Join-Path $subDir $item.Hash
        if ((Test-Path $dest) -and ((Get-Item $dest).Length -eq $item.Size)) {
            $skipped++
            continue
        }
        New-Item -ItemType Directory -Force -Path $subDir | Out-Null
        $url = "https://resources.download.minecraft.net/$prefix/$($item.Hash)"
        Invoke-WebRequest -Uri $url -OutFile $dest -UseBasicParsing
        if ($done % 25 -eq 0 -or $done -eq $total) {
            Write-Host "[assets] Audio progress: $done / $total (cached: $skipped)"
        }
    }
    Write-Host "[assets] Audio sync complete ($total files)." -ForegroundColor Green
}

Write-Host "[assets] Done! Local assets are ready in: $OutDir" -ForegroundColor Green
