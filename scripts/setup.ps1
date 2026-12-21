<#
    Hezflix setup check for Windows.
    Verifies what the build actually needs (Rust + a C++17 compiler) and tells
    you the exact command to fix whatever is missing. Works with either Rust
    host: MSVC (needs VS Build Tools) or GNU (needs a mingw-w64 g++ / w64devkit).
#>

$ErrorActionPreference = "Continue"
$ok = $true

function Test-Tool($name, $probe) {
    $found = $null
    try { $found = & $probe 2>$null } catch {}
    if ($LASTEXITCODE -eq 0 -and $found) {
        Write-Host "  [ok]   $name" -ForegroundColor Green
        Write-Host "         $($found -join ' ')" -ForegroundColor DarkGray
        return $true
    }
    Write-Host "  [miss] $name" -ForegroundColor Yellow
    return $false
}

Write-Host "`nHezflix setup check`n" -ForegroundColor Cyan

if (-not (Test-Tool "rustc" { rustc --version })) {
    $ok = $false
    Write-Host "         install:  winget install Rustlang.Rustup   (then: rustup default stable)" -ForegroundColor DarkGray
}

if (-not (Test-Tool "cargo" { cargo --version })) {
    $ok = $false
    Write-Host "         comes with rustup" -ForegroundColor DarkGray
}

$hostLine = (& rustc -vV 2>$null | Select-String -Pattern '^host:' | Select-Object -First 1)
$hostTriple = if ($hostLine) { ($hostLine -replace '^host:\s*', '').Trim() } else { '' }
if ($hostTriple) { Write-Host "         rust host: $hostTriple" -ForegroundColor DarkGray }

if ($hostTriple -match 'windows-gnu') {
    # GNU Rust host: the C++ filter engine needs a mingw-w64 g++.
    $gxx = Get-Command g++ -ErrorAction SilentlyContinue
    if ($gxx) {
        $ver = (& $gxx.Source --version 2>$null | Select-Object -First 1)
        Write-Host "  [ok]   g++ (mingw-w64 C++ compiler)" -ForegroundColor Green
        Write-Host "         $($gxx.Source) — $ver" -ForegroundColor DarkGray
    } else {
        $ok = $false
        Write-Host "  [miss] g++ (needed by native/hezfilter with a GNU Rust host)" -ForegroundColor Yellow
        Write-Host "         put a mingw-w64 g++ on PATH, e.g. w64devkit's bin folder" -ForegroundColor DarkGray
        Write-Host "         (or switch to the MSVC host: rustup default stable-msvc + VS Build Tools)" -ForegroundColor DarkGray
    }
} else {
    # MSVC Rust host: the C++ filter engine needs Visual Studio Build Tools.
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $msvc = $null
    if (Test-Path $vswhere) {
        $msvc = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    }
    if ($msvc) {
        Write-Host "  [ok]   MSVC C++ tools" -ForegroundColor Green
        Write-Host "         $msvc" -ForegroundColor DarkGray
    } else {
        $ok = $false
        Write-Host "  [miss] MSVC C++ tools (needed by native/hezfilter)" -ForegroundColor Yellow
        Write-Host "         install:  winget install Microsoft.VisualStudio.2022.BuildTools" -ForegroundColor DarkGray
        Write-Host "         add only the 'MSVC v143 C++ build tools' component + Windows SDK," -ForegroundColor DarkGray
        Write-Host "         or use the GNU host (stable-x86_64-pc-windows-gnu + w64devkit)" -ForegroundColor DarkGray
    }
}

Write-Host ""
if ($ok) {
    Write-Host "Ready. Run:  cargo run -p hezflix-windows" -ForegroundColor Green
    Write-Host "Tests:      cargo test -p hez-core" -ForegroundColor DarkGray
    Write-Host "Optional:   .\scripts\fetch-ublock-lite.ps1   (real uBO Lite extension)" -ForegroundColor DarkGray
} else {
    Write-Host "Fix the missing items above, then run this script again." -ForegroundColor Yellow
    exit 1
}
