#!/usr/bin/env pwsh
# Package the HappyClaw Rust host for Windows.
#
# Produces dist/happyclaw-rs-<version>-win64.zip containing:
#   hc.exe                      the host binary
#   data/migrations/*.sql       the schema the host applies on first run
#   data/i18n/*.json            embedded-copy fallback for tooling
#   README.md, docs/            the status matrix and the rewrite plan
#   start-happyclaw.ps1         launcher with the HAPPYCLAW_HOST rollback switch
#
# The dashboard is not bundled: copy the React build to <home>/dashboard, or run
# with dashboard hosting disabled (the default when the directory is absent).
#
# Usage: pwsh -File scripts/package-windows.ps1 [-TargetDir <dir>]

param(
    [string]$TargetDir = "dist"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    Write-Host "building release binary..."
    cargo build --release -p hc-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $version = (Select-String -Path "crates/hc-cli/Cargo.toml" -Pattern '^version' |
        Select-Object -First 1).Line -replace '^version\s*=\s*"', '' -replace '"', ''
    if (-not $version) { $version = "0.0.0" }

    $stage = Join-Path $TargetDir "happyclaw-rs-$version-win64"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item "target/release/hc.exe" (Join-Path $stage "hc.exe")
    Copy-Item "README.md" $stage -ErrorAction SilentlyContinue
    Copy-Item "docs" $stage -Recurse -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Path (Join-Path $stage "data/migrations") -Force | Out-Null
    Copy-Item "data/migrations/*.sql" (Join-Path $stage "data/migrations")
    if (Test-Path "data/i18n") {
        New-Item -ItemType Directory -Path (Join-Path $stage "data/i18n") -Force | Out-Null
        Copy-Item "data/i18n/*.json" (Join-Path $stage "data/i18n")
    }

    $launcher = @"
# HappyClaw launcher. Set HAPPYCLAW_HOST=python to fall back to the Python host.
`$exe = Join-Path `$PSScriptRoot "hc.exe"
if (`$env:HAPPYCLAW_HOST -eq "python") {
    Write-Host "HAPPYCLAW_HOST=python -> start the Python host instead (python -m happyclaw)."
    exit 3
}
& `$exe run --port `$env:HAPPYCLAW_PORT
"@
    Set-Content -Path (Join-Path $stage "start-happyclaw.ps1") -Value $launcher -Encoding UTF8

    $zip = Join-Path $TargetDir "happyclaw-rs-$version-win64.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
    Write-Host "packaged: $zip"
} finally {
    Pop-Location
}
