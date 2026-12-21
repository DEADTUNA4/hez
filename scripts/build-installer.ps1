param(
    [string]$Version = "0.0.3",
    [string]$TargetDir,
    [string]$AeriSourceDir
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $repoRoot "dist\windows"
$downloads = Join-Path $repoRoot "website\downloads"

if ($Version.StartsWith("v")) { $Version = $Version.Substring(1) }
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must use the x.y.z format." }

if (Test-Path "E:\rustup-home") { $env:RUSTUP_HOME = "E:\rustup-home" }
if (Test-Path "E:\cargo-home") { $env:CARGO_HOME = "E:\cargo-home" }
if (Test-Path "E:\Temp") {
    $env:TEMP = "E:\Temp"
    $env:TMP = "E:\Temp"
}
foreach ($path in @("E:\cargo-home\bin", "E:\w64devkit\bin")) {
    if (Test-Path $path) { $env:PATH = "$path;$env:PATH" }
}

$wixCandidates = @(
    "C:\Program Files (x86)\WiX Toolset v3.14\bin",
    "C:\Program Files (x86)\WiX Toolset v3.11\bin"
)
$wixBin = $wixCandidates | Where-Object { Test-Path (Join-Path $_ "heat.exe") } | Select-Object -First 1
if (-not $wixBin) {
    $heat = Get-Command heat.exe -ErrorAction SilentlyContinue
    if ($heat) { $wixBin = Split-Path -Parent $heat.Source }
}
if (-not $wixBin) { throw "WiX Toolset v3 was not found." }
$env:PATH = "$wixBin;$env:PATH"

$packageArgs = @{}
if ($TargetDir) { $packageArgs.TargetDir = $TargetDir }
if ($AeriSourceDir) { $packageArgs.AeriSourceDir = $AeriSourceDir }
& (Join-Path $PSScriptRoot "package-windows.ps1") @packageArgs
if ($LASTEXITCODE -ne 0) { throw "Windows package build failed." }

New-Item -ItemType Directory -Path $downloads -Force | Out-Null
$msiName = "Hez-Setup-$Version.msi"
$zipName = "Hez-Windows-$Version.zip"
$msiPath = Join-Path $downloads $msiName
$zipPath = Join-Path $downloads $zipName
$harvest = Join-Path $env:TEMP "hez-harvested.wxs"
$obj = Join-Path $env:TEMP "hez-installer.wixobj"
$harvestObj = Join-Path $env:TEMP "hez-harvested.wixobj"

& (Join-Path $wixBin "heat.exe") dir $dist -cg AppFiles -dr INSTALLFOLDER -srd -sreg -sfrag -gg -var var.SourceDir -out $harvest
if ($LASTEXITCODE -ne 0) { throw "WiX Heat failed." }

[xml]$harvestXml = Get-Content $harvest -Raw
$ns = [System.Xml.XmlNamespaceManager]::new($harvestXml.NameTable)
$ns.AddNamespace("w", "http://schemas.microsoft.com/wix/2006/wi")
foreach ($component in $harvestXml.SelectNodes("//w:Component", $ns)) {
    foreach ($file in $component.SelectNodes("w:File", $ns)) {
        $file.RemoveAttribute("KeyPath")
    }
    $marker = $harvestXml.CreateElement("RegistryValue", $ns.LookupNamespace("w"))
    $marker.SetAttribute("Root", "HKCU")
    $marker.SetAttribute("Key", "Software\Hez\Components\$($component.GetAttribute('Id'))")
    $marker.SetAttribute("Name", "installed")
    $marker.SetAttribute("Type", "integer")
    $marker.SetAttribute("Value", "1")
    $marker.SetAttribute("KeyPath", "yes")
    [void]$component.AppendChild($marker)
}
$componentGroup = $harvestXml.SelectSingleNode("//w:ComponentGroup[@Id='AppFiles']", $ns)
foreach ($directory in $harvestXml.SelectNodes("//w:Directory", $ns)) {
    $directoryId = $directory.GetAttribute("Id")
    $hash = [System.Security.Cryptography.MD5]::HashData([System.Text.Encoding]::UTF8.GetBytes($directoryId))
    $folderComponentId = "RemoveFolder_$directoryId"
    $folderComponent = $harvestXml.CreateElement("Component", $ns.LookupNamespace("w"))
    $folderComponent.SetAttribute("Id", $folderComponentId)
    $folderComponent.SetAttribute("Guid", ([guid]::new($hash)).ToString("B").ToUpperInvariant())
    $removeFolder = $harvestXml.CreateElement("RemoveFolder", $ns.LookupNamespace("w"))
    $removeFolder.SetAttribute("Id", $folderComponentId)
    $removeFolder.SetAttribute("Directory", $directoryId)
    $removeFolder.SetAttribute("On", "uninstall")
    [void]$folderComponent.AppendChild($removeFolder)
    $marker = $harvestXml.CreateElement("RegistryValue", $ns.LookupNamespace("w"))
    $marker.SetAttribute("Root", "HKCU")
    $marker.SetAttribute("Key", "Software\Hez\Folders\$directoryId")
    $marker.SetAttribute("Name", "installed")
    $marker.SetAttribute("Type", "integer")
    $marker.SetAttribute("Value", "1")
    $marker.SetAttribute("KeyPath", "yes")
    [void]$folderComponent.AppendChild($marker)
    [void]$directory.AppendChild($folderComponent)

    $reference = $harvestXml.CreateElement("ComponentRef", $ns.LookupNamespace("w"))
    $reference.SetAttribute("Id", $folderComponentId)
    [void]$componentGroup.AppendChild($reference)
}
$rootRef = $harvestXml.SelectSingleNode("//w:DirectoryRef[@Id='INSTALLFOLDER']", $ns)
$rootComponent = $harvestXml.CreateElement("Component", $ns.LookupNamespace("w"))
$rootComponent.SetAttribute("Id", "RemoveFolder_INSTALLFOLDER")
$rootComponent.SetAttribute("Guid", "{8E338D20-13C0-4ADE-8D93-71275DAD4EBC}")
$removeRoot = $harvestXml.CreateElement("RemoveFolder", $ns.LookupNamespace("w"))
$removeRoot.SetAttribute("Id", "RemoveFolder_INSTALLFOLDER")
$removeRoot.SetAttribute("Directory", "INSTALLFOLDER")
$removeRoot.SetAttribute("On", "uninstall")
[void]$rootComponent.AppendChild($removeRoot)
$rootMarker = $harvestXml.CreateElement("RegistryValue", $ns.LookupNamespace("w"))
$rootMarker.SetAttribute("Root", "HKCU")
$rootMarker.SetAttribute("Key", "Software\Hez\Folders\INSTALLFOLDER")
$rootMarker.SetAttribute("Name", "installed")
$rootMarker.SetAttribute("Type", "integer")
$rootMarker.SetAttribute("Value", "1")
$rootMarker.SetAttribute("KeyPath", "yes")
[void]$rootComponent.AppendChild($rootMarker)
[void]$rootRef.AppendChild($rootComponent)
$rootComponentRef = $harvestXml.CreateElement("ComponentRef", $ns.LookupNamespace("w"))
$rootComponentRef.SetAttribute("Id", "RemoveFolder_INSTALLFOLDER")
[void]$componentGroup.AppendChild($rootComponentRef)
$harvestXml.Save($harvest)

& (Join-Path $wixBin "candle.exe") -nologo "-dSourceDir=$dist" "-dProductVersion=$Version" -out $obj (Join-Path $PSScriptRoot "HezInstaller.wxs")
if ($LASTEXITCODE -ne 0) { throw "WiX Candle failed for the installer definition." }
& (Join-Path $wixBin "candle.exe") -nologo "-dSourceDir=$dist" "-dProductVersion=$Version" -out $harvestObj $harvest
if ($LASTEXITCODE -ne 0) { throw "WiX Candle failed for the application files." }

& (Join-Path $wixBin "light.exe") -nologo -ext WixUIExtension -out $msiPath -pdbout (Join-Path $env:TEMP "hez-installer.wixpdb") $obj $harvestObj
if ($LASTEXITCODE -ne 0) { throw "WiX Light failed to link the installer." }

if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path (Join-Path $dist "*") -DestinationPath $zipPath -CompressionLevel Optimal

Write-Host "Built -> $msiPath" -ForegroundColor Green
Write-Host "Built -> $zipPath" -ForegroundColor Green
