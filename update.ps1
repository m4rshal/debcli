# Rebuilds debcli, reinstalls program files (config and profile backups are preserved),
# and updates the P0 Scoop packages. Use -SkipBuild to reinstall the existing binary.
[CmdletBinding()]
param([switch]$SkipBuild, [switch]$SkipScoop)
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
. (Join-Path $src 'lib\common.ps1')
if (-not $SkipBuild) { & (Join-Path $src 'build.ps1') }
& (Join-Path $src 'install.ps1') -SkipScoop
if (-not $SkipScoop -and (Get-Command scoop -CommandType ExternalScript -ErrorAction SilentlyContinue)) {
    foreach ($pkg in @($script:DebcliP0Packages.Values)) {
        Write-Host "[..] scoop update $pkg"
        & scoop update $pkg
    }
}
