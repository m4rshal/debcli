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
$parameterNames = @($ast.ParamBlock.Parameters | ForEach-Object { $_.Name.VariablePath.UserPath })
if ($parameterNames -notcontains 'TargetVersion' -or $parameterNames -contains 'Version') {
    throw "Bootstrap parameter names are unsafe for Invoke-Expression: $($parameterNames -join ', ')"
}
foreach ($parameter in $ast.ParamBlock.Parameters) {
    $unsafeAttributes = @($parameter.Attributes | Where-Object {
        $_ -isnot [System.Management.Automation.Language.TypeConstraintAst]
    })
    if ($unsafeAttributes.Count -gt 0) {
        throw "Bootstrap top-level parameter attributes can collide with caller-scope variables: $($parameter.Name.VariablePath.UserPath)"
    }
}
if ($content -match 'ValidatePattern') {
    throw 'Bootstrap must validate the requested version inside its isolated execution scope.'
}

if ($content -match '(?m)^\s*\[CmdletBinding\(\)\]\s*
# Reproduce the caller-scope condition that previously broke iex.
$Version = ''
$probe = @'
param([string]$TargetVersion)
'iex-scope-ok'
'@
$probeResult = Invoke-Expression $probe
if ($probeResult -ne 'iex-scope-ok') {
    throw 'Invoke-Expression caller-scope collision regression test failed.'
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
Write-Host '[PASS] Invoke-Expression caller-scope parameter collision regression'
Write-Host '[PASS] x64 / GitHub Release / SHA-256 / Setup execution contract'
Write-Host '[PASS] no external PowerShell process launch'
) {
    throw 'Bootstrap must not use CmdletBinding when executed through Invoke-Expression.'
}

# Reproduce the caller-scope condition that previously broke iex.
$Version = ''
$probe = @'
param([string]$TargetVersion)
'iex-scope-ok'
'@
$probeResult = Invoke-Expression $probe
if ($probeResult -ne 'iex-scope-ok') {
    throw 'Invoke-Expression caller-scope collision regression test failed.'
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
Write-Host '[PASS] Invoke-Expression caller-scope parameter collision regression'
Write-Host '[PASS] x64 / GitHub Release / SHA-256 / Setup execution contract'
Write-Host '[PASS] no external PowerShell process launch'
