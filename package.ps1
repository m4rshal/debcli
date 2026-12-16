# Builds the portable ZIP, Setup EXE, and SHA-256 files under dist\ (ignored by git).
# Installed and portable layouts are both documented in README.md.
[CmdletBinding()]
param([switch]$SkipBuild, [switch]$SkipSetup)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
if (-not $SkipBuild) { & (Join-Path $root 'build.ps1') }
$exe = Join-Path $root 'rs\target\release\debcli.exe'
$version = (& $exe --version).Split(' ')[1]
if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -cne "v$version") {
    throw "Git tag $($env:GITHUB_REF_NAME) does not match package version $version."
}
$name = "debcli-$version-portable"
$stage = Join-Path $root "dist\$name"
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item -LiteralPath $exe -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'portable.ps1') -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'THIRD_PARTY_NOTICES.md') -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'config\debcli.default.json') -Destination $stage
Set-Content -LiteralPath (Join-Path $stage 'commands.txt') -Encoding ASCII -Value @(& $exe list)
$zip = Join-Path $root "dist\$name.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
$size = (Get-Item -LiteralPath $zip).Length
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
Set-Content -LiteralPath "$zip.sha256" -Value "$hash  $name.zip" -Encoding ASCII
Write-Host ("[ok] {0} ({1:N0} bytes)" -f $zip, $size)
if (-not $SkipSetup) {
    & (Join-Path $root 'build-setup.ps1') -SkipBuild
}
