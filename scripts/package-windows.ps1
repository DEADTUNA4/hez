<#
    Builds a release Windows binary and lays it out the way Hez expects at runtime:

        dist/windows/hez.exe
        dist/windows/resources/extensions/...   (optional, uBO Lite)
        dist/windows/resources/music/...        (legacy optional Music files)

    Uses E:\rustup-home, E:\cargo-home and E:\w64devkit automatically when present.
#>

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$out = Join-Path $repoRoot "dist\windows"

if (Test-Path "E:\rustup-home") { $env:RUSTUP_HOME = "E:\rustup-home" }
if (Test-Path "E:\cargo-home")  { $env:CARGO_HOME  = "E:\cargo-home" }
if (Test-Path "E:\cargo-home\bin") { $env:PATH = "E:\cargo-home\bin;$env:PATH" }
if (Test-Path "E:\w64devkit\bin")  { $env:PATH = "E:\w64devkit\bin;$env:PATH" }

Push-Location $repoRoot
try {
    cargo build --release -p hezflix-windows
} finally {
    Pop-Location
}

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Path $out -Force | Out-Null

Copy-Item (Join-Path $repoRoot "target\release\hez.exe") (Join-Path $out "hez.exe")

$ext = Join-Path $repoRoot "resources\extensions"
if (Test-Path $ext) {
    Copy-Item $ext (Join-Path $out "resources\extensions") -Recurse -Force
}

Write-Host "Built -> $out\hez.exe" -ForegroundColor Green
