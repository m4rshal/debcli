# Diagnoses the debcli environment. Exit code 1 when a FAIL is found.
$ErrorActionPreference = 'Continue'
$src = $PSScriptRoot
. (Join-Path $src 'lib\common.ps1')
$debcliHome = Get-DebcliHome
$binDir = Join-Path $debcliHome 'bin'
$fail = 0

function Write-Result {
    param([string]$Level, [string]$Message)
    Write-Host ("[{0}] {1}" -f $Level, $Message)
    if ($Level -eq 'FAIL') { $script:fail++ }
}

# PowerShell version
Write-Result 'INFO' "PowerShell $($PSVersionTable.PSVersion) (Windows PowerShell 5.1 is the baseline)"

# Coreutils (Microsoft) on PATH
$ls = Get-Command ls.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if ($ls -and $ls.Source -like '*coreutils*') { Write-Result 'PASS' "Coreutils found: $($ls.Source)" }
elseif ($ls) { Write-Result 'WARN' "ls.exe found but not from Coreutils: $($ls.Source)" }
else { Write-Result 'FAIL' 'ls.exe not found on PATH' }

# P0 binaries from other packages
foreach ($bin in @('sed', 'grep', 'awk', 'less', 'wget', 'curl', 'dig', 'df')) {
    $c = Get-Command ($bin + '.exe') -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { Write-Result 'PASS' "$bin -> $($c.Source)" }
    else { Write-Result 'WARN' "$bin not found (run install.ps1)" }
}

# Install directory and config
if (Test-Path -LiteralPath $debcliHome) { Write-Result 'PASS' "install dir: $debcliHome" }
else { Write-Result 'FAIL' "install dir missing: $debcliHome (run build.ps1 and install.ps1)" }

$cfgPath = Join-Path $debcliHome 'config\debcli.json'
$cfg = $null
if (Test-Path -LiteralPath $cfgPath) {
    try {
        $cfg = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
        Write-Result 'PASS' "config parses: $cfgPath"
    } catch { Write-Result 'FAIL' "config is not valid JSON: $cfgPath" }
} else { Write-Result 'FAIL' "config missing: $cfgPath" }

# Multicall binary and per-command entries
$exe = Join-Path $binDir 'debcli.exe'
if (Test-Path -LiteralPath $exe) {
    $ver = & $exe --version 2>$null
    Write-Result 'PASS' "debcli.exe present: $ver"
    $manifest = Join-Path $debcliHome 'share\commands.txt'
    if (Test-Path -LiteralPath $manifest) {
        $missing = @()
        $names = @(Get-Content -LiteralPath $manifest)
        foreach ($n in $names) {
            if (-not (Test-Path -LiteralPath (Join-Path $binDir ($n + '.exe')))) { $missing += $n }
        }
        if ($missing.Count -eq 0) { Write-Result 'PASS' "all $($names.Count) command entries present in bin" }
        else { Write-Result 'FAIL' "missing command entries: $($missing -join ', ') (run install.ps1)" }
    } else { Write-Result 'WARN' 'command manifest missing (run install.ps1)' }
} else { Write-Result 'FAIL' "debcli.exe missing in $binDir (run build.ps1 and install.ps1)" }

# PATH
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (@($userPath -split ';') -contains $binDir) { Write-Result 'PASS' 'user PATH contains debcli bin' }
else { Write-Result 'WARN' 'user PATH does not contain debcli bin (run install.ps1)' }

# Profile blocks
foreach ($target in Get-DebcliProfileTargets) {
    if (Test-DebcliProfileBlock -ProfilePath $target) { Write-Result 'PASS' "profile block present: $target" }
    else { Write-Result 'WARN' "profile block missing: $target" }
}

# Live check: a child shell loads the profile; each override must resolve to a function.
if ($cfg -and $cfg.enabled -and $cfg.aliasOverrides) {
    $names = @($cfg.aliasOverrides.PSObject.Properties | ForEach-Object { $_.Name })
    $probe = ($names | ForEach-Object { "'$_'" }) -join ','
    $lines = & powershell.exe -NoLogo -Command "foreach(`$n in $probe){ `$n + '=' + (Get-Command `$n -ErrorAction SilentlyContinue | Select-Object -First 1).CommandType }" 2>$null
    foreach ($line in @($lines)) {
        if ($line -match '^(\w+)=(\w*)$') {
            $name = $matches[1]; $type = $matches[2]
            if ($type -eq 'Function') { Write-Result 'PASS' "$name resolves to the native command (function)" }
            else { Write-Result 'WARN' "$name resolves to $type in a new shell; open a new terminal or check PATH" }
        }
    }
    foreach ($prop in $cfg.aliasOverrides.PSObject.Properties) {
        if (Get-Alias -Name $prop.Name -ErrorAction SilentlyContinue) {
            Write-Result 'INFO' "built-in PowerShell alias '$($prop.Name)' is replaced by $($prop.Value) in new shells"
        }
    }
}

# Commands that are refused on purpose
Write-Result 'INFO' 'unsupported on Windows (exit 3): chown, mount, umount, locate, htop; ip/route changes; top interactive mode'
Write-Result 'INFO' 'see COMPATIBILITY.md for every known difference from the Linux tools'

Write-Host ""
if ($fail -eq 0) { Write-Host "doctor: no failures"; exit 0 }
Write-Host "doctor: $fail failure(s)"; exit 1
