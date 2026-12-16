[CmdletBinding()]
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$exe = Join-Path $root 'rs\target\release\debcli.exe'
$dist = Join-Path $root 'dist'
[void][IO.Directory]::CreateDirectory($dist)

if (-not $SkipBuild) {
    Push-Location (Join-Path $root 'rs')
    try {
        cargo build --locked --release
        if ($LASTEXITCODE) { throw 'debcli 本体のビルドに失敗しました。' }
        cargo test --locked --release
        if ($LASTEXITCODE) { throw 'debcli のテストに失敗しました。' }
    } finally { Pop-Location }
}
if (-not (Test-Path -LiteralPath $exe)) { throw "debcli.exe がありません: $exe" }

$metadata = cargo metadata --manifest-path (Join-Path $root 'rs\Cargo.toml') --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cargo metadata の取得に失敗しました。' }
$version = $metadata.packages | Where-Object { $_.name -eq 'debcli' } | Select-Object -First 1 -ExpandProperty version
if (-not $version) { throw 'debcli のバージョンを取得できません。' }

$env:DEBCLI_SETUP_VERSION = $version
$env:DEBCLI_SETUP_EXE = $exe
$env:DEBCLI_INSTALL_PS1 = Join-Path $root 'install.ps1'
$env:DEBCLI_UNINSTALL_PS1 = Join-Path $root 'uninstall.ps1'
$env:DEBCLI_COMMON_PS1 = Join-Path $root 'lib\common.ps1'
$env:DEBCLI_COMPAT_PS1 = Join-Path $root 'share\debcli-compat.ps1'
$env:DEBCLI_DEFAULT_CONFIG = Join-Path $root 'config\debcli.default.json'

try {
    $test = Join-Path $dist 'debcli-setup-tests.exe'
    rustc --edition=2024 --target $target --test (Join-Path $root 'installer\main.rs') -o $test
    if ($LASTEXITCODE) { throw 'Setup テストのビルドに失敗しました。' }
    & $test
    if ($LASTEXITCODE) { throw 'Setup テストに失敗しました。' }
    Remove-Item -LiteralPath $test -Force

    $name = "Debcli-Setup-$version-windows-x64.exe"
    $output = Join-Path $dist $name
    rustc --edition=2024 --target $target -C opt-level=3 -C strip=symbols (Join-Path $root 'installer\main.rs') -o $output
    if ($LASTEXITCODE) { throw 'Setup EXE のビルドに失敗しました。' }
    $reported = (& $output --version)
    if ($LASTEXITCODE -or $reported.Trim() -ne "debcli Setup $version") { throw 'Setup EXE の起動確認に失敗しました。' }
    $hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
    Set-Content -LiteralPath "$output.sha256" -Value "$hash  $name" -Encoding ASCII
    Write-Output $output
} finally {
    Remove-Item Env:DEBCLI_SETUP_VERSION,Env:DEBCLI_SETUP_EXE,Env:DEBCLI_INSTALL_PS1,Env:DEBCLI_UNINSTALL_PS1,Env:DEBCLI_COMMON_PS1,Env:DEBCLI_COMPAT_PS1,Env:DEBCLI_DEFAULT_CONFIG -ErrorAction SilentlyContinue
}
