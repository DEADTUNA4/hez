param([string]$DestinationDir)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$musicDir = if ($DestinationDir) { $DestinationDir } else { Join-Path $repoRoot "resources\music" }
$version = "0.5.0"
$archiveName = "aeri-portable-$version.zip"
$expectedSha256 = "9ac63227bf825c00cb94b533728b886d46fc8c1b92b03f6175f8f7836b54b920"
$expectedExeSha256 = "7279a2cc587c4ff3453ab4c1703b2f3398944ff28355c0352f54dedb820077f4"
$url = "https://github.com/grapedjuice/ytm-rs/releases/download/v$version/$archiveName"
$existingExe = Join-Path $musicDir "ytm-rs.exe"
if (Test-Path $existingExe) {
    $existingSha256 = (Get-FileHash $existingExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($existingSha256 -eq $expectedExeSha256) {
        Write-Host "Aeri $version is already present."
        return
    }
    throw "Aeri already exists at $musicDir with a different checksum; refusing to overwrite it."
}

$tempRoot = Join-Path $env:TEMP ("hez-aeri-" + [guid]::NewGuid().ToString("N"))
$archive = Join-Path $tempRoot $archiveName
$extracted = Join-Path $tempRoot "extracted"

try {
    New-Item -ItemType Directory -Path $extracted -Force | Out-Null
    Invoke-WebRequest -Uri $url -OutFile $archive

    $actualSha256 = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualSha256 -ne $expectedSha256) {
        throw "Aeri archive SHA-256 mismatch: expected $expectedSha256, got $actualSha256."
    }

    Expand-Archive -LiteralPath $archive -DestinationPath $extracted
    $extractedExe = Join-Path $extracted "ytm-rs.exe"
    if (-not (Test-Path $extractedExe) -or
        (Get-FileHash $extractedExe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expectedExeSha256) {
        throw "Aeri executable SHA-256 mismatch."
    }
    New-Item -ItemType Directory -Path $musicDir -Force | Out-Null
    foreach ($file in @("ytm-rs.exe", "portable.txt", "README.md", "LICENSE")) {
        $source = Join-Path $extracted $file
        if (-not (Test-Path $source)) {
            throw "Aeri archive is missing $file."
        }
        Copy-Item $source $musicDir -Force
    }
}
finally {
    if (Test-Path $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
