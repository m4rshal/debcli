# Removes debcli: profile block, PATH entry and program files. Scoop packages are NOT removed.
[CmdletBinding()]
param(
    [switch]$KeepFiles,        # keep the install directory (config and backups)
    [switch]$RestoreBackup     # restore the most recent profile backup instead of only removing the block
)
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
. (Join-Path $src 'lib\common.ps1')
$debcliHome = Get-DebcliHome
$binDir = Join-Path $debcliHome 'bin'
$loader = Join-Path $debcliHome 'share\debcli-compat.ps1'

foreach ($target in Get-DebcliProfileTargets) {
    if ($RestoreBackup) {
        $latest = Get-ChildItem -Path (Join-Path $debcliHome 'backup') -Filter ((Split-Path -Leaf $target) + '.*.bak') -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime | Select-Object -Last 1
        if ($latest) {
            Copy-Item -LiteralPath $latest.FullName -Destination $target -Force
            Write-Host "[ok] restored $target from $($latest.Name)"
            continue
        }
        Write-Host "[warn] no backup for $target; removing block instead"
    }
    $r = Remove-DebcliProfileBlock -ProfilePath $target
    Write-Host "[ok] profile block $r : $target"
}

$p = Remove-DebcliUserPath -Dir $binDir
Write-Host "[ok] user PATH entry $p"

if (-not $KeepFiles) {
    # Keep backup\ so a profile can still be restored after uninstall.
    Get-ChildItem -LiteralPath $debcliHome -Exclude 'backup' -ErrorAction SilentlyContinue |
        Remove-Item -Recurse -Force
    Write-Host "[ok] program files removed (backup kept in $(Join-Path $debcliHome 'backup'))"
}
Write-Host "Done. Open a NEW PowerShell window. Scoop packages were left installed."
