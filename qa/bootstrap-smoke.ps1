$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$path = Join-Path $root 'bootstrap.ps1'
if (-not (Test-Path -LiteralPath $path)) { throw "Bootstrap script missing: $path" }

$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$errors)
if ($errors.Count -gt 0) {
    $details = $errors | ForEach-Object { "$($_.Extent.StartLineNumber): $($_.Message)" }
    throw "Bootstrap PowerShell parse failed:$([Environment]::NewLine)$($details -join [Environment]::NewLine)"
}

$content = Get-Content -LiteralPath $path -Raw
if ($ast.ParamBlock) {
    throw 'Bootstrap must not declare a script-level param block when executed through Invoke-Expression.'
}
if ($content -match '(?m)^\s*\[CmdletBinding\(\)\]\s*$') {
    throw 'Bootstrap must not use CmdletBinding when executed through Invoke-Expression.'
}
if ($content -notmatch 'DEBCLI_BOOTSTRAP_VERSION' -or $content -notmatch 'DEBCLI_BOOTSTRAP_SILENT') {
    throw 'Bootstrap environment-based optional settings are missing.'
}

# Reproduce the IEX-safe pattern: parameters belong to an invoked scriptblock, not the IEX script.
$Version = ''
$probe = @'
& {
    param([string]$TargetVersion)
    if ($TargetVersion -eq '0.1.0') { 'iex-scope-ok' }
} '0.1.0'
'@
$probeResult = Invoke-Expression $probe
if ($probeResult -ne 'iex-scope-ok') {
    throw 'Invoke-Expression scriptblock parameter regression test failed.'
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
Write-Host '[PASS] Bootstrap PowerShell syntax'
Write-Host '[PASS] Invoke-Expression nested scriptblock parameter regression'
Write-Host '[PASS] x64 / GitHub Release / SHA-256 / Setup execution contract'
Write-Host '[PASS] no external PowerShell process launch'
