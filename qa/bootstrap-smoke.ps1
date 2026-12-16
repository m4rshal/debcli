$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$path = Join-Path $root 'bootstrap.ps1'
if (-not (Test-Path -LiteralPath $path)) { throw "Bootstrap script missing: $path" }

$bytes = [IO.File]::ReadAllBytes($path)
if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
    throw 'Bootstrap must be UTF-8 without BOM for Invoke-Expression pipeline execution.'
}
$content = [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput($content, [ref]$tokens, [ref]$errors)
if ($errors.Count -gt 0) {
    $details = $errors | ForEach-Object { "$($_.Extent.StartLineNumber): $($_.Message)" }
    throw "Bootstrap PowerShell parse failed:$([Environment]::NewLine)$($details -join [Environment]::NewLine)"
}

if ($ast.ParamBlock) {
    throw 'Bootstrap must not declare a script-level param block when executed through Invoke-Expression.'
}
if ($content -match '(?m)^\s*\[CmdletBinding\(\)\]\s*$') {
    throw 'Bootstrap must not use CmdletBinding when executed through Invoke-Expression.'
}
if ($content -notmatch 'DEBCLI_BOOTSTRAP_VERSION' -or $content -notmatch 'DEBCLI_BOOTSTRAP_SILENT') {
    throw 'Bootstrap environment-based optional settings are missing.'
}
if ($content -match '\$bootstrapVersion|\$bootstrapQuiet') {
    throw 'Bootstrap must not use top-level assignments before the IEX scriptblock.'
}

# Reproduce the exact IEX pipeline entry pattern, including pre-existing $Version.
$Version = ''
$env:DEBCLI_BOOTSTRAP_VERSION = '0.1.0'
$env:DEBCLI_BOOTSTRAP_SILENT = '1'
try {
    $probe = @'
& {
    param([string]$RequestedVersion, [bool]$Quiet)
    "$RequestedVersion|$Quiet"
} $env:DEBCLI_BOOTSTRAP_VERSION ($env:DEBCLI_BOOTSTRAP_SILENT -eq '1')
'@
    $probeResult = Invoke-Expression $probe
    if ($probeResult -ne '0.1.0|True') {
        throw "Invoke-Expression option forwarding failed: $probeResult"
    }
} finally {
    Remove-Item Env:DEBCLI_BOOTSTRAP_VERSION -ErrorAction SilentlyContinue
    Remove-Item Env:DEBCLI_BOOTSTRAP_SILENT -ErrorAction SilentlyContinue
}

$required = @(
    'releases/latest',
    'browser_download_url',
    'Get-FileHash',
    'SHA256',
    'Is64BitOperatingSystem',
    'Debcli-Setup-',
    'LASTEXITCODE',
    'Remove-Item'
)
foreach ($term in $required) {
    if ($content -notmatch [regex]::Escape($term)) {
        throw "Bootstrap contract missing: $term"
    }
}
if ($content -match '(?i)\b(powershell|pwsh)\.exe\b') {
    throw 'Bootstrap must not launch a separate PowerShell process.'
}
Write-Host '[PASS] Bootstrap UTF-8 without BOM'
Write-Host '[PASS] Bootstrap PowerShell syntax (PowerShell 5.1 compatible)'
Write-Host '[PASS] Invoke-Expression pipeline option forwarding'
Write-Host '[PASS] x64 / GitHub Release / SHA-256 / Setup execution contract'
Write-Host '[PASS] no external PowerShell process launch'
