<#
    Builds a release Windows binary and lays it out the way Hez expects at runtime:

        dist/windows/hez.exe
        dist/windows/resources/extensions/...   (optional, uBO Lite)
        dist/windows/resources/music/...        (embedded Aeri app and license)

    Uses E:\rustup-home, E:\cargo-home and E:\w64devkit automatically when present.
#>

param(
    [string]$TargetDir,
    [string]$AeriSourceDir
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$out = Join-Path $repoRoot "dist\windows"
if (-not $TargetDir) { $TargetDir = Join-Path $repoRoot "target" }
if (-not [System.IO.Path]::IsPathRooted($TargetDir)) {
    $TargetDir = Join-Path $repoRoot $TargetDir
}

if (Test-Path "E:\rustup-home") { $env:RUSTUP_HOME = "E:\rustup-home" }
if (Test-Path "E:\cargo-home")  { $env:CARGO_HOME  = "E:\cargo-home" }
if (Test-Path "E:\cargo-home\bin") { $env:PATH = "E:\cargo-home\bin;$env:PATH" }
if (Test-Path "E:\w64devkit\bin")  { $env:PATH = "E:\w64devkit\bin;$env:PATH" }

$musicSource = if ($AeriSourceDir) {
    if (-not [System.IO.Path]::IsPathRooted($AeriSourceDir)) {
        $AeriSourceDir = Join-Path $repoRoot $AeriSourceDir
    }
    $AeriSourceDir
} else {
    Join-Path $repoRoot "resources\music"
}
$musicExe = Join-Path $musicSource "ytm-rs.exe"
if (-not (Test-Path $musicExe)) {
    if ($AeriSourceDir) {
        throw "The selected Aeri source is missing ytm-rs.exe: $musicExe"
    }
    & (Join-Path $PSScriptRoot "fetch-aeri.ps1") -DestinationDir $musicSource
}
if (-not (Test-Path $musicExe)) {
    throw "Aeri is missing. Run scripts\fetch-aeri.ps1 before packaging."
}
$expectedAeriSha256 = "7279a2cc587c4ff3453ab4c1703b2f3398944ff28355c0352f54dedb820077f4"
$actualAeriSha256 = (Get-FileHash $musicExe -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualAeriSha256 -ne $expectedAeriSha256) {
    throw "Aeri checksum mismatch; refusing to package an unverified executable."
}
foreach ($file in @("portable.txt", "README.md", "LICENSE")) {
    if (-not (Test-Path (Join-Path $musicSource $file))) {
        throw "Aeri package file is missing: $(Join-Path $musicSource $file)"
    }
}

$extensionsSource = Join-Path $repoRoot "resources\extensions"
$uBlockManifest = Join-Path $extensionsSource "ublock-origin-lite\manifest.json"
if (-not (Test-Path $uBlockManifest)) {
    & (Join-Path $PSScriptRoot "fetch-ublock-lite.ps1") `
        -Version "2026.1218.1630" `
        -Destination (Join-Path $extensionsSource "ublock-origin-lite")
}
if (-not (Test-Path $uBlockManifest)) {
    throw "uBlock Origin Lite is missing. Run scripts\fetch-ublock-lite.ps1 before packaging."
}
$uBlock = Get-Content $uBlockManifest -Raw | ConvertFrom-Json
if ($uBlock.version -ne "2026.1218.1630" -or
    -not (Test-Path (Join-Path $extensionsSource "ublock-origin-lite\LICENSE.txt"))) {
    throw "The uBlock Origin Lite package version or license is invalid."
}

Push-Location $repoRoot
try {
    cargo build --release -p hezflix-windows --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) {
        throw "Windows release build failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Path $out -Force | Out-Null

$binary = Join-Path $TargetDir "release\hez.exe"
if (-not (Test-Path $binary)) {
    throw "Windows release executable was not produced: $binary"
}
Copy-Item $binary (Join-Path $out "hez.exe")

Copy-Item $extensionsSource (Join-Path $out "resources\extensions") -Recurse -Force
Copy-Item (Join-Path $repoRoot "LICENSE") $out -Force
Copy-Item (Join-Path $repoRoot "THIRD_PARTY_NOTICES.md") $out -Force

$musicOut = Join-Path $out "resources\music"
New-Item -ItemType Directory -Path $musicOut -Force | Out-Null
foreach ($file in @("ytm-rs.exe", "portable.txt", "README.md", "LICENSE")) {
    $source = Join-Path $musicSource $file
    if (-not (Test-Path $source)) {
        throw "Aeri package file is missing: $source"
    }
    Copy-Item $source $musicOut -Force
}

Write-Host "Built -> $out\hez.exe" -ForegroundColor Green
