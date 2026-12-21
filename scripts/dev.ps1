<#
    Run Hezflix in development (debug build, devtools enabled, console visible).
    Extra arguments are passed straight to cargo, e.g.:

        .\scripts\dev.ps1 -- --release
#>

param([Parameter(ValueFromRemainingArguments = $true)] $Rest)

$ErrorActionPreference = "Stop"
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo run -p hezflix-windows @Rest
} finally {
    Pop-Location
}
