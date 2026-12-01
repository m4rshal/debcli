# Builds the Rust multicall binary (release) and runs its unit tests.
[CmdletBinding()]
param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot 'rs')
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
    if (-not $SkipTests) {
        cargo test --release
        if ($LASTEXITCODE -ne 0) { throw "cargo test failed (exit $LASTEXITCODE)" }
    }
} finally {
    Pop-Location
}
Write-Host "[ok] build complete: $(Join-Path $PSScriptRoot 'rs\target\release\debcli.exe')"
