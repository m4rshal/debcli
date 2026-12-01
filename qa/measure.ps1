# Release measurements for debcli: binary size, startup time, installed footprint and the DLLs
# the executable imports (read from its PE import table; no external tools needed).
# Usage: powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\measure.ps1 [-Runs 20]
[CmdletBinding()]
param([int]$Runs = 20)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'rs\target\release\debcli.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "release binary missing: $exe (run build.ps1)" }

function Get-PeImports {
    param([string]$Path)
    $b = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    if ([BitConverter]::ToUInt32($b, $pe) -ne 0x00004550) { throw 'not a PE file' }
    $coff = $pe + 4
    $sections = [BitConverter]::ToUInt16($b, $coff + 2)
    $optSize = [BitConverter]::ToUInt16($b, $coff + 16)
    $opt = $coff + 20
    $pe32plus = ([BitConverter]::ToUInt16($b, $opt) -eq 0x20B)
    $dirs = if ($pe32plus) { $opt + 112 } else { $opt + 96 }
    $importRva = [BitConverter]::ToUInt32($b, $dirs + 8)
    $secs = @()
    for ($i = 0; $i -lt $sections; $i++) {
        $s = $opt + $optSize + $i * 40
        $secs += [pscustomobject]@{
            VA  = [BitConverter]::ToUInt32($b, $s + 12)
            VS  = [BitConverter]::ToUInt32($b, $s + 8)
            Raw = [BitConverter]::ToUInt32($b, $s + 20)
        }
    }
    $toOff = {
        param($rva)
        foreach ($s in $secs) {
            if ($rva -ge $s.VA -and $rva -lt ($s.VA + [Math]::Max($s.VS, 1))) { return ($rva - $s.VA + $s.Raw) }
        }
        return -1
    }
    $off = & $toOff $importRva
    $names = @()
    while ($true) {
        $nameRva = [BitConverter]::ToUInt32($b, $off + 12)
        if ($nameRva -eq 0) { break }
        $no = & $toOff $nameRva
        $end = $no
        while ($b[$end] -ne 0) { $end++ }
        $names += [Text.Encoding]::ASCII.GetString($b, $no, $end - $no)
        $off += 20
    }
    return $names
}

$info = Get-Item -LiteralPath $exe
"binary: $($info.FullName)"
"size:   {0:N0} bytes ({1:N2} MiB)" -f $info.Length, ($info.Length / 1MB)

$sw = [Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -lt $Runs; $i++) { & $exe --version | Out-Null }
$sw.Stop()
"startup: {0:N1} ms per run (--version, {1} runs, includes process creation)" -f ($sw.Elapsed.TotalMilliseconds / $Runs), $Runs

$sw.Restart()
for ($i = 0; $i -lt $Runs; $i++) { & $exe ip -br a | Out-Null }
$sw.Stop()
"ip -br a: {0:N1} ms per run" -f ($sw.Elapsed.TotalMilliseconds / $Runs)

$imports = @(Get-PeImports -Path $exe | Sort-Object -Unique)
"imported DLLs ({0}):" -f $imports.Count
$imports | ForEach-Object { "  $_" }
$crt = $imports | Where-Object { $_ -match '^(vcruntime|msvcp)' }
if ($crt) { "note: needs the Visual C++ runtime ($($crt -join ', ')); present on normal Windows installs with VC++ redistributable" }
"note: api-ms-win-* and all other names above are Windows system components."

$installed = Join-Path $env:LOCALAPPDATA 'Programs\debcli\bin'
if (Test-Path -LiteralPath $installed) {
    $files = Get-ChildItem -LiteralPath $installed -Filter '*.exe'
    $logical = ($files | Measure-Object -Property Length -Sum).Sum
    # hard-linked entries share one set of blocks: count that binary once
    $physical = 0
    $linkedSizes = @()
    foreach ($f in $files) {
        $lnk = (Get-Item -LiteralPath $f.FullName).LinkType
        if ($lnk -eq 'HardLink') { $linkedSizes += $f.Length } else { $physical += $f.Length }
    }
    if ($linkedSizes.Count -gt 0) { $physical += ($linkedSizes | Measure-Object -Maximum).Maximum }
    "installed bin: {0} entries, {1:N0} bytes apparent, {2:N0} bytes on disk (hard links count once)" -f $files.Count, $logical, $physical
}
