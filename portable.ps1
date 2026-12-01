# Portable setup: creates bin\ next to debcli.exe with one hard link per command.
# It does NOT touch the PowerShell profile, the registry or the user PATH.
# Usage: powershell -NoProfile -ExecutionPolicy RemoteSigned -File portable.ps1 [-AddToUserPath]
[CmdletBinding()]
param([switch]$AddToUserPath)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$exe = Join-Path $here 'debcli.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "debcli.exe not found next to portable.ps1 ($here)" }
$bin = Join-Path $here 'bin'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $bin 'debcli.exe') -Force
$names = @(& (Join-Path $bin 'debcli.exe') list)
if ($LASTEXITCODE -ne 0 -or $names.Count -eq 0) { throw 'debcli.exe list failed' }
foreach ($n in $names) {
    $link = Join-Path $bin ($n + '.exe')
    if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link -Force }
    try {
        New-Item -ItemType HardLink -Path $link -Target (Join-Path $bin 'debcli.exe') -ErrorAction Stop | Out-Null
    } catch {
        Copy-Item -LiteralPath (Join-Path $bin 'debcli.exe') -Destination $link -Force
    }
}
Write-Host "[ok] $((& (Join-Path $bin 'debcli.exe') --version))"
Write-Host "[ok] $($names.Count) command entries in $bin"
if ($AddToUserPath) {
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @($current -split ';' | Where-Object { $_ -ne '' })
    if ($parts -notcontains $bin) {
        [Environment]::SetEnvironmentVariable('Path', (@($parts) + $bin) -join ';', 'User')
        Write-Host "[ok] added to user PATH: $bin (open a new terminal)"
    } else {
        Write-Host "[--] already on user PATH"
    }
} else {
    Write-Host "Add to PATH for this session: `$env:Path += ';$bin'"
}
