$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$path = Join-Path $root 'bootstrap.ps1'
if (-not (Test-Path -LiteralPath $path)) { throw "Bootstrap script missing: $path" }

$tokens = $null
$errors = $null
[void][System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$errors)
if ($errors.Count -gt 0) {
    $details = $errors | ForEach-Object { "$($_.Extent.StartLineNumber): $($_.Message)" }
    throw "Bootstrap PowerShell parse failed:$([Environment]::NewLine)$($details -join [Environment]::NewLine)"
}

$content = Get-Content -LiteralPath $path -Raw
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
Write-Host '[PASS] Bootstrap PowerShell syntax'
Write-Host '[PASS] x64 / GitHub Release / SHA-256 / Setup execution contract'
Write-Host '[PASS] no external PowerShell process launch'
