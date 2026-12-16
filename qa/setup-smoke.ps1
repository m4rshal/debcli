[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (cargo metadata --manifest-path (Join-Path $root 'rs\Cargo.toml') --locked --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object { $_.name -eq 'debcli' } | Select-Object -First 1 -ExpandProperty version
if ($LASTEXITCODE) { throw 'Cargo metadata の取得に失敗しました。' }

$setup = Join-Path $root "dist\Debcli-Setup-$version-windows-x64.exe"
$installRoot = Join-Path $env:LOCALAPPDATA 'Programs\debcli'
$setupRoot = Join-Path $env:LOCALAPPDATA 'DebcliSetup'
$regPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\m4rshal.Debcli'
$common = Join-Path $root 'lib\common.ps1'
. $common
$profiles = @(Get-DebcliProfileTargets | Select-Object -Unique)
$profileSnapshots = @{}
foreach ($path in $profiles) {
    $profileSnapshots[$path] = if (Test-Path -LiteralPath $path) {
        [pscustomobject]@{ Exists = $true; Bytes = [IO.File]::ReadAllBytes($path) }
    } else {
        [pscustomobject]@{ Exists = $false; Bytes = $null }
    }
}
$pathBefore = [Environment]::GetEnvironmentVariable('Path', 'User')

if (Test-Path -LiteralPath $regPath) { throw 'QAを開始できません: debcliの製品登録が既にあります。' }
if (Test-Path -LiteralPath $installRoot) { throw 'QAを開始できません: debcliの導入先が既にあります。' }
if (Test-Path -LiteralPath $setupRoot) { throw 'QAを開始できません: Setupの配置先が既にあります。' }
if (-not (Test-Path -LiteralPath $setup)) { throw "Setup EXE がありません: $setup" }

function Invoke-Setup {
    param([string[]]$Arguments)
    & $setup @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Setup command failed: $($Arguments -join ' ') (exit $LASTEXITCODE)" }
}

try {
    Invoke-Setup @('install', '--silent')

    if (-not (Test-Path -LiteralPath $regPath)) { throw 'HKCUアンインストール登録がありません。' }
    $registration = Get-ItemProperty -LiteralPath $regPath
    if ($registration.DebcliOwner -ne 'm4rshal.Debcli') { throw '製品所有者マーカーが一致しません。' }
    if ($registration.DisplayVersion -ne $version) { throw 'DisplayVersionが一致しません。' }
    if ($registration.UninstallString -notmatch 'DebcliSetup') { throw 'UninstallStringが永続Setupを指していません。' }
    if ($registration.QuietUninstallString -notmatch '--silent') { throw 'QuietUninstallStringにsilent指定がありません。' }

    $installedExe = Join-Path $installRoot 'bin\debcli.exe'
    if (-not (Test-Path -LiteralPath $installedExe)) { throw 'debcli.exeが導入されていません。' }
    & $installedExe --version | Out-Null
    if ($LASTEXITCODE -ne 0) { throw '導入済みdebcli.exeを起動できません。' }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains (Join-Path $installRoot 'bin')) { throw 'ユーザーPATHにbinが追加されていません。' }
    foreach ($profile in $profiles) {
        if (-not (Test-DebcliProfileBlock -ProfilePath $profile)) { throw "PowerShell profileに管理ブロックがありません: $profile" }
    }

    Invoke-Setup @('status')
    Invoke-Setup @('update', '--silent')
    Invoke-Setup @('repair', '--silent')
    Invoke-Setup @('uninstall', '--silent')

    if (Test-Path -LiteralPath $regPath) { throw 'アンインストール後も製品登録が残っています。' }
    if (Test-Path -LiteralPath $installedExe) { throw 'アンインストール後もdebcli.exeが残っています。' }
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -contains (Join-Path $installRoot 'bin')) { throw 'アンインストール後もユーザーPATHが残っています。' }
    foreach ($profile in $profiles) {
        if (Test-DebcliProfileBlock -ProfilePath $profile) { throw "アンインストール後も管理ブロックが残っています: $profile" }
    }
    $persistentSetup = Join-Path $setupRoot "Debcli-Setup-$version-windows-x64.exe"
    if (-not (Test-Path -LiteralPath $persistentSetup)) { throw 'アンインストール後に永続Setupが保持されていません。' }

    Write-Host '[PASS] install / status / update / repair / uninstall'
    Write-Host '[PASS] HKCU registration and persistent Setup'
    Write-Host '[PASS] debcli binary, user PATH, PowerShell profiles'
    Write-Host '[PASS] uninstall removes app integration and retains profile backups'
}
finally {
    # The GitHub-hosted runner is disposable. Restore its original user state.
    if (Test-Path -LiteralPath $regPath) {
        $owner = (Get-ItemProperty -LiteralPath $regPath -ErrorAction SilentlyContinue).DebcliOwner
        if ($owner -eq 'm4rshal.Debcli' -and (Test-Path -LiteralPath $setup)) {
            & $setup uninstall --silent
        }
    }
    [Environment]::SetEnvironmentVariable('Path', $pathBefore, 'User')
    foreach ($path in $profiles) {
        $snapshot = $profileSnapshots[$path]
        if ($snapshot.Exists) {
            $dir = Split-Path -Parent $path
            if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
            [IO.File]::WriteAllBytes($path, $snapshot.Bytes)
        } elseif (Test-Path -LiteralPath $path) {
            Remove-Item -LiteralPath $path -Force
        }
    }
    if (Test-Path -LiteralPath $regPath) {
        $owner = (Get-ItemProperty -LiteralPath $regPath -ErrorAction SilentlyContinue).DebcliOwner
        if ($owner -eq 'm4rshal.Debcli') { Remove-Item -LiteralPath $regPath -Recurse -Force }
    }
    if (Test-Path -LiteralPath $installRoot) { Remove-Item -LiteralPath $installRoot -Recurse -Force }
    if (Test-Path -LiteralPath $setupRoot) { Remove-Item -LiteralPath $setupRoot -Recurse -Force }
}
