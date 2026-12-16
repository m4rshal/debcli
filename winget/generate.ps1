[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Installer,
    [string]$OutputRoot = "$PSScriptRoot\..\dist\winget",
    [switch]$Validate
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$metadata = cargo metadata --manifest-path (Join-Path $root 'rs\Cargo.toml') --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cargo metadata の取得に失敗しました。' }
$version = $metadata.packages | Where-Object { $_.name -eq 'debcli' } | Select-Object -First 1 -ExpandProperty version
$expected = "Debcli-Setup-$version-windows-x64.exe"
$item = Get-Item -LiteralPath $Installer
if ($item.Name -cne $expected) { throw "Setup ファイル名が一致しません: $expected" }
$hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
$release = "https://github.com/m4rshal/debcli/releases/download/v$version/$expected"
$dest = Join-Path $OutputRoot "m\m4rshal\Debcli\$version"
[void][IO.Directory]::CreateDirectory($dest)

$versionManifest = @'
# yaml-language-server: $schema=https://aka.ms/winget-manifest.version.1.6.0.schema.json
PackageIdentifier: m4rshal.Debcli
PackageVersion: __VERSION__
DefaultLocale: ja-JP
ManifestType: version
ManifestVersion: 1.6.0
'@
$versionManifest = $versionManifest.Replace('__VERSION__', $version)

$installerManifest = @'
# yaml-language-server: $schema=https://aka.ms/winget-manifest.installer.1.6.0.schema.json
PackageIdentifier: m4rshal.Debcli
PackageVersion: __VERSION__
InstallerType: exe
Scope: user
InstallModes:
- interactive
- silent
- silentWithProgress
InstallerSwitches:
  Silent: install --silent
  SilentWithProgress: install --silent
UpgradeBehavior: install
Installers:
- Architecture: x64
  InstallerUrl: __RELEASE__
  InstallerSha256: __SHA256__
  AppsAndFeaturesEntries:
  - DisplayName: debcli
    Publisher: m4rshal
    DisplayVersion: __VERSION__
    ProductCode: m4rshal.Debcli
ManifestType: installer
ManifestVersion: 1.6.0
'@
$installerManifest = $installerManifest.Replace('__VERSION__', $version).Replace('__RELEASE__', $release).Replace('__SHA256__', $hash)

$jaManifest = @'
# yaml-language-server: $schema=https://aka.ms/winget-manifest.defaultLocale.1.6.0.schema.json
PackageIdentifier: m4rshal.Debcli
PackageVersion: __VERSION__
PackageLocale: ja-JP
Publisher: m4rshal
PublisherUrl: https://github.com/m4rshal
PackageName: debcli
PackageUrl: https://github.com/m4rshal/debcli
License: MIT
LicenseUrl: https://github.com/m4rshal/debcli/blob/main/LICENSE
ShortDescription: Windows ネイティブ環境で Linux 互換 CLI コマンドを利用するツール
Description: |
  WSL、仮想マシン、Linux カーネルを必要とせず、Windows ネイティブ環境で Linux 互換の CLI コマンドを提供します。
  Rust 製のマルチコールバイナリと PowerShell 連携で動作します。
  WinGet 版は debcli 本体を管理し、Scoop パッケージ自体の更新や削除は行いません。
ReleaseNotesUrl: __RELEASE_NOTES__
Tags:
- cli
- linux
- powershell
- rust
- windows
ManifestType: defaultLocale
ManifestVersion: 1.6.0
'@
$jaManifest = $jaManifest.Replace('__VERSION__', $version).Replace('__RELEASE_NOTES__', "https://github.com/m4rshal/debcli/releases/tag/v$version")

$enManifest = @'
# yaml-language-server: $schema=https://aka.ms/winget-manifest.locale.1.6.0.schema.json
PackageIdentifier: m4rshal.Debcli
PackageVersion: __VERSION__
PackageLocale: en-US
Publisher: m4rshal
PublisherUrl: https://github.com/m4rshal
PackageName: debcli
PackageUrl: https://github.com/m4rshal/debcli
License: MIT
LicenseUrl: https://github.com/m4rshal/debcli/blob/main/LICENSE
ShortDescription: Linux-compatible CLI commands for native Windows environments
Description: |
  Provides Linux-compatible command-line tools on Windows without requiring WSL, a virtual machine, or a Linux kernel.
  Uses a Rust multicall binary and PowerShell integration.
  The WinGet package manages debcli itself and does not update or uninstall Scoop packages.
ReleaseNotesUrl: __RELEASE_NOTES__
Tags:
- cli
- linux
- powershell
- rust
- windows
ManifestType: locale
ManifestVersion: 1.6.0
'@
$enManifest = $enManifest.Replace('__VERSION__', $version).Replace('__RELEASE_NOTES__', "https://github.com/m4rshal/debcli/releases/tag/v$version")

$files = @{
    "m4rshal.Debcli.yaml" = $versionManifest
    "m4rshal.Debcli.installer.yaml" = $installerManifest
    "m4rshal.Debcli.locale.ja-JP.yaml" = $jaManifest
    "m4rshal.Debcli.locale.en-US.yaml" = $enManifest
}
$utf8 = [Text.UTF8Encoding]::new($false)
foreach ($entry in $files.GetEnumerator()) {
    [IO.File]::WriteAllText((Join-Path $dest $entry.Key), $entry.Value, $utf8)
}
if ($Validate) {
    winget validate --manifest $dest
    if ($LASTEXITCODE) { throw 'WinGet マニフェストの検証に失敗しました。' }
}
Write-Output $dest
