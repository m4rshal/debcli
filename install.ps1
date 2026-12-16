# Installs debcli for the current user. Idempotent. No admin rights.
[CmdletBinding()]
param(
    [switch]$SkipScoop,    # do not install missing P0 tools via Scoop
    [switch]$SkipPath,     # do not modify the user PATH
    [switch]$NoCompletionHint # suppress the source-tree doctor.ps1 hint for bundled Setup
)
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
. (Join-Path $src 'lib\common.ps1')

$debcliHome = Get-DebcliHome
$binDir    = Join-Path $debcliHome 'bin'
$cfgDir    = Join-Path $debcliHome 'config'
$shareDir  = Join-Path $debcliHome 'share'
foreach ($d in @($binDir, $cfgDir, $shareDir, (Join-Path $debcliHome 'backup'))) {
    New-Item -ItemType Directory -Force -Path $d | Out-Null
}

# 1. Program files (always refreshed: owned by this project).
Copy-Item -LiteralPath (Join-Path $src 'share\debcli-compat.ps1') -Destination $shareDir -Force
Write-Host "[ok] loader copied to $shareDir"

# 2. Multicall binary and one executable per command (ip.exe, ss.exe, ...).
$exeSrc = Join-Path $src 'rs\target\release\debcli.exe'
if (-not (Test-Path -LiteralPath $exeSrc)) {
    throw "debcli.exe not built. Run build.ps1 first ($exeSrc missing)."
}
$exeDst = Join-Path $binDir 'debcli.exe'
Copy-Item -LiteralPath $exeSrc -Destination $exeDst -Force
$version = (& $exeDst --version)
Write-Host "[ok] $version"
$names = @(& $exeDst list)
if ($LASTEXITCODE -ne 0 -or $names.Count -eq 0) { throw "debcli.exe list failed" }
$manifestPath = Join-Path $shareDir 'commands.txt'
$previous = @()
if (Test-Path -LiteralPath $manifestPath) { $previous = @(Get-Content -LiteralPath $manifestPath) }

# Each command name is a hard link to debcli.exe (no extra disk space, no admin rights on NTFS).
# If linking fails (e.g. FAT volume), fall back to a copy.
function Set-CommandEntry {
    param([string]$Target, [string]$Link)
    if (Test-Path -LiteralPath $Link) { Remove-Item -LiteralPath $Link -Force }
    try {
        New-Item -ItemType HardLink -Path $Link -Target $Target -ErrorAction Stop | Out-Null
        return 'link'
    } catch {
        Copy-Item -LiteralPath $Target -Destination $Link -Force
        return 'copy'
    }
}
$linked = 0
$copied = 0
foreach ($n in $names) {
    if ((Set-CommandEntry -Target $exeDst -Link (Join-Path $binDir ($n + '.exe'))) -eq 'link') { $linked++ } else { $copied++ }
}
Write-Host "[ok] command entries: $linked hard link(s), $copied copy(ies)"
foreach ($stale in ($previous | Where-Object { $names -notcontains $_ })) {
    Remove-Item -LiteralPath (Join-Path $binDir ($stale + '.exe')) -Force -ErrorAction SilentlyContinue
    Write-Host "[ok] removed stale command $stale"
}
Set-Content -LiteralPath $manifestPath -Value $names -Encoding ASCII
Write-Host "[ok] commands installed: $($names -join ', ')"

# 3. Config: created once; later installs only ADD keys that are missing (user edits are kept).
$cfgDst = Join-Path $cfgDir 'debcli.json'
if (-not (Test-Path -LiteralPath $cfgDst)) {
    Copy-Item -LiteralPath (Join-Path $src 'config\debcli.default.json') -Destination $cfgDst
    Write-Host "[ok] default config created: $cfgDst"
} else {
    $cur = Get-Content -LiteralPath $cfgDst -Raw -Encoding UTF8 | ConvertFrom-Json
    $def = Get-Content -LiteralPath (Join-Path $src 'config\debcli.default.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $added = @()
    foreach ($p in $def.aliasOverrides.PSObject.Properties) {
        if (-not ($cur.aliasOverrides.PSObject.Properties.Name -contains $p.Name)) {
            $cur.aliasOverrides | Add-Member -NotePropertyName $p.Name -NotePropertyValue $p.Value
            $added += $p.Name
        }
    }
    if ($added.Count -gt 0) {
        Backup-DebcliFile $cfgDst | Out-Null
        $cur | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $cfgDst -Encoding UTF8
        Write-Host "[ok] config: added alias overrides: $($added -join ', ')"
    } else {
        Write-Host "[--] existing config kept: $cfgDst"
    }
}

# 4. P0 tools. Only missing ones are installed; existing tools are never replaced.
$missing = @()
foreach ($bin in $script:DebcliP0Packages.Keys) {
    if (-not (Get-Command ($bin + '.exe') -CommandType Application -ErrorAction SilentlyContinue)) {
        $missing += $script:DebcliP0Packages[$bin]
    }
}
if ($missing.Count -eq 0) {
    Write-Host "[--] P0 tools already present"
} elseif ($SkipScoop) {
    Write-Host "[warn] missing P0 packages (skipped): $($missing -join ', ')"
} elseif (Get-Command scoop -CommandType ExternalScript -ErrorAction SilentlyContinue) {
    foreach ($pkg in $missing) {
        Write-Host "[..] scoop install main/$pkg"
        & scoop install "main/$pkg"
    }
} else {
    Write-Host "[warn] scoop not found; install manually: $($missing -join ', ')"
}

# 5. PowerShell profile(s): one managed block each. Other profile content is untouched.
$loader = Join-Path $shareDir 'debcli-compat.ps1'
foreach ($target in Get-DebcliProfileTargets) {
    $dir = Split-Path -Parent $target
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $state = Set-DebcliProfileBlock -ProfilePath $target -LoaderPath $loader
    Write-Host "[ok] profile $state : $target"
}

# 6. PATH (user scope). debcli bin is appended, so existing tools keep precedence.
if (-not $SkipPath) {
    $r = Add-DebcliUserPath -Dir $binDir
    Write-Host "[ok] user PATH: $r ($binDir)"
}

Write-Host ""
Write-Host "Done. Open a NEW PowerShell window."
if (-not $NoCompletionHint) { Write-Host "Run doctor.ps1 from the source tree to verify the installation." }
