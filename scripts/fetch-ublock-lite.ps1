<#
    Downloads the latest uBlock Origin Lite Chromium build and unpacks it where
    the Windows host looks for extensions:

        resources/extensions/ublock-origin-lite/manifest.json

    WebView2 can load unpacked MV3 extensions, so this is the real uBO Lite
    running inside every app webview. The built-in C++ engine keeps running as
    a fallback.
#>

param(
    [string]$Version = "2026.1218.1630",
    [string]$Destination = ""
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Destination)) {
    $Destination = Join-Path $repoRoot "resources\extensions\ublock-origin-lite"
}

$headers = @{ "User-Agent" = "hezflix-setup"; "Accept" = "application/vnd.github+json" }
$api = if ($Version -eq "latest") {
    "https://api.github.com/repos/uBlockOrigin/uBOL-home/releases/latest"
} else {
    "https://api.github.com/repos/uBlockOrigin/uBOL-home/releases/tags/$Version"
}

Write-Host "Resolving uBO Lite release ($Version)…" -ForegroundColor Cyan
$release = Invoke-RestMethod -Uri $api -Headers $headers
$asset = $release.assets | Where-Object { $_.name -like "*.chromium.zip" } | Select-Object -First 1
if (-not $asset) { throw "No *.chromium.zip asset in release $($release.tag_name)" }

$expectedSha256 = if ($Version -eq "2026.1218.1630") {
    "2d2e82a714af645f79a7701dc145f4a0bbf75f966df007bc3830b123f62b14c7"
} else {
    $null
}
$zip = Join-Path $env:TEMP ("hez-ubolite-" + [guid]::NewGuid().ToString("N") + ".zip")
Write-Host "Downloading $($asset.name)…" -ForegroundColor Cyan
try {
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zip
    if ($expectedSha256) {
        $actualSha256 = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actualSha256 -ne $expectedSha256) {
            throw "uBlock Origin Lite archive SHA-256 mismatch."
        }
    }

    if (Test-Path $Destination) { Remove-Item $Destination -Recurse -Force }
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    Expand-Archive -Path $zip -DestinationPath $Destination -Force

    # Some releases nest everything one folder deep; flatten so manifest.json sits
    # directly in the destination.
    $manifest = Get-ChildItem -Path $Destination -Recurse -Filter manifest.json |
        Sort-Object { $_.FullName.Length } | Select-Object -First 1
    if ($manifest -and $manifest.DirectoryName -ne $Destination) {
        $nested = $manifest.DirectoryName
        Get-ChildItem -Path $nested -Force | ForEach-Object {
            Move-Item -Path $_.FullName -Destination $Destination -Force
        }
        Remove-Item $nested -Recurse -Force
    }

    if (-not (Test-Path (Join-Path $Destination "manifest.json"))) {
        throw "Extraction finished but no manifest.json found in $Destination"
    }
}
finally {
    if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
}

Write-Host "uBO Lite $($release.tag_name) installed -> $Destination" -ForegroundColor Green
Write-Host "Restart Hezflix to load it." -ForegroundColor DarkGray
