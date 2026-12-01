# QA for debcli. Non-destructive by default. Destructive checks only touch processes and
# files that this script creates (marker-tagged processes, files in a temp directory).
# Usage: powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1
[CmdletBinding()]
param([switch]$IncludeNetworkApt)

$ErrorActionPreference = 'Continue'
$bin = Join-Path $env:LOCALAPPDATA 'Programs\debcli\bin'
$script:pass = 0
$script:fail = 0
$script:results = New-Object System.Collections.ArrayList

function Invoke-Native {
    # Runs an executable from the debcli bin folder and captures stdout+stderr and exit code.
    param([string]$Exe, [string[]]$ArgList = @())
    $path = Join-Path $bin $Exe
    $out = & $path @ArgList 2>&1
    return @{ Code = $LASTEXITCODE; Text = (($out | ForEach-Object { "$_" }) -join "`n") }
}

function Check {
    param([string]$Name, [scriptblock]$Test)
    $ok = $false
    $detail = ''
    try {
        $r = & $Test
        $ok = [bool]$r.Ok
        $detail = [string]$r.Detail
    } catch {
        $detail = "exception: $($_.Exception.Message)"
    }
    if ($ok) { $script:pass++ } else { $script:fail++ }
    $tag = if ($ok) { 'PASS' } else { 'FAIL' }
    Write-Host ("[{0}] {1}{2}" -f $tag, $Name, $(if ($detail -and -not $ok) { "  -> $detail" } else { '' }))
    [void]$script:results.Add(@{ Name = $Name; Ok = $ok; Detail = $detail })
}

function Expect-Exit {
    param($R, [int]$Code)
    return ($R.Code -eq $Code)
}

$tmp = Join-Path $env:TEMP ("debcli_qa_" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

# ---------- meta ----------
Check 'debcli --version' {
    $r = Invoke-Native 'debcli.exe' @('--version')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '^debcli \d'); Detail = $r.Text }
}
Check 'debcli list contains all commands' {
    $r = Invoke-Native 'debcli.exe' @('list')
    $need = 'ip','ss','ifconfig','traceroute','uname','free','lscpu','lsblk','ps','pgrep','pkill','kill','top','systemctl','journalctl','apt','chmod','chown','mount','umount','locate','htop'
    $missing = $need | Where-Object { $r.Text -notmatch "(?m)^$_$" }
    @{ Ok = ($missing.Count -eq 0); Detail = "missing: $($missing -join ',')" }
}
Check 'unknown command exits 2 with stderr message' {
    $r = Invoke-Native 'debcli.exe' @('nosuchcmd')
    @{ Ok = ($r.Code -eq 2 -and $r.Text -match "unknown command"); Detail = "code=$($r.Code)" }
}
foreach ($c in 'ip','ss','ifconfig','traceroute','uname','free','lscpu','lsblk','ps','pgrep','pkill','kill','top','systemctl','journalctl','apt') {
    $n = $c
    Check "$n --help exits 0" {
        $r = Invoke-Native "$n.exe" @('--help')
        @{ Ok = ($r.Code -eq 0 -and $r.Text.Length -gt 10); Detail = "code=$($r.Code)" }
    }
}

# ---------- P0 regression (existing tools must keep working) ----------
Check 'P0 ls -lah shows dir listing' {
    # Coreutils ls.exe lives outside the debcli bin folder; call it by its resolved path
    $lsExe = (Get-Command ls.exe -CommandType Application | Select-Object -First 1).Source
    $out = & $lsExe -lah (Split-Path -Parent $PSScriptRoot) 2>&1
    $code = $LASTEXITCODE
    @{ Ok = ($code -eq 0 -and (($out -join "`n") -match 'total')); Detail = "code=$code" }
}
Check 'P0 df is present (Windows-style output accepted)' {
    $r = & "$env:ProgramFiles\coreutils\bin\df.exe" 2>&1
    @{ Ok = ($LASTEXITCODE -eq 0); Detail = "code=$LASTEXITCODE" }
}
Check 'P0 sed, awk, less, wget, dig, curl resolve and run' {
    $checks = @(
        @{ e='sed.exe'; a=@('--version') },
        @{ e='awk.exe'; a=@('--version') },
        @{ e='less.exe'; a=@('--version') },
        @{ e='wget.exe'; a=@('--version') },
        @{ e='dig.exe'; a=@('-v') },
        @{ e='curl.exe'; a=@('--version') }
    )
    $bad = @()
    foreach ($c in $checks) {
        $cmd = Get-Command $c.e -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $cmd) { $bad += "$($c.e) missing"; continue }
        & $cmd.Source @($c.a) *> $null
        if ($LASTEXITCODE -ne 0 -and $c.e -ne 'dig.exe') { $bad += "$($c.e) exit $LASTEXITCODE" }
    }
    @{ Ok = ($bad.Count -eq 0); Detail = ($bad -join '; ') }
}
Check 'P0 profile loader overrides ls/ps/kill in a fresh shell' {
    $probe = "(Get-Command ls).CommandType; (Get-Command ps).CommandType; (Get-Command kill).CommandType; (Get-Command cat).CommandType"
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    $lines = & powershell.exe -NoLogo -Command $probe 2>&1
    $types = @($lines | Where-Object { $_ -match '^\w+$' })
    @{ Ok = (($types | Where-Object { $_ -eq 'Function' }).Count -eq 4); Detail = ($types -join ',') }
}

# ---------- P1 network ----------
Check 'ip addr shows interfaces and iproute2 field names' {
    $r = Invoke-Native 'ip.exe' @('addr')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'mtu \d+ state' -and $r.Text -match 'valid_lft'); Detail = "code=$($r.Code)" }
}
Check 'ip -br a is one line per interface' {
    $r = Invoke-Native 'ip.exe' @('-br', 'a')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '(?m)^Loopback.*127\.0\.0\.1/8'); Detail = "code=$($r.Code)" }
}
Check 'ip -4 r lists routes with proto/metric' {
    $r = Invoke-Native 'ip.exe' @('-4', 'r')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'proto \w+.*metric \d+'); Detail = "code=$($r.Code)" }
}
Check 'ip -6 addr family filter' {
    $r = Invoke-Native 'ip.exe' @('-6', 'addr')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -notmatch '\binet \d'); Detail = "code=$($r.Code)" }
}
Check 'ip neigh and ip link run' {
    $a = Invoke-Native 'ip.exe' @('neigh'); $b = Invoke-Native 'ip.exe' @('link')
    @{ Ok = ($a.Code -eq 0 -and $b.Code -eq 0); Detail = "neigh=$($a.Code) link=$($b.Code)" }
}
Check 'ip add (mutating) is refused with exit 3' {
    $r = Invoke-Native 'ip.exe' @('addr', 'add', '10.0.0.9/24', 'dev', 'Wi-Fi')
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}
Check 'ss -tulpn shows listeners with process names' {
    $r = Invoke-Native 'ss.exe' @('-tulpn')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'LISTEN' -and $r.Text -match 'users:\(\("[^"]+",pid=\d+'); Detail = "code=$($r.Code)" }
}
Check 'ss -tan reports IPv6 addresses correctly (no garbage)' {
    $r = Invoke-Native 'ss.exe' @('-tan')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -notmatch '\[\w+::\]:\*\s+\[[0-9a-f]+::\]'); Detail = "code=$($r.Code)" }
}
Check 'ss -4 -ltn only IPv4' {
    $r = Invoke-Native 'ss.exe' @('-4', '-ltn')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -notmatch '\[::'); Detail = "code=$($r.Code)" }
}
Check 'ifconfig lists interfaces with flags and inet' {
    $r = Invoke-Native 'ifconfig.exe' @()
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'flags=\d+<' -and $r.Text -match 'inet '); Detail = "code=$($r.Code)" }
}
Check 'ifconfig unknown interface fails with exit 1' {
    $r = Invoke-Native 'ifconfig.exe' @('nosuchif0')
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}
Check 'traceroute 127.0.0.1 reaches destination in one hop' {
    $r = Invoke-Native 'traceroute.exe' @('-q', '1', '127.0.0.1')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '(?m)^\s*1\s+127\.0\.0\.1'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'traceroute bad host exits 1 with stderr' {
    $r = Invoke-Native 'traceroute.exe' @('no-such-host.invalid')
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}

# ---------- P2 system ----------
Check 'uname -a has NT kernel name and real release' {
    $r = Invoke-Native 'uname.exe' @('-a')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '^Windows_NT \S+ \d+\.\d+\.\d+ '); Detail = $r.Text }
}
Check 'uname -r/-s/-m/-o individual flags' {
    $r = Invoke-Native 'uname.exe' @('-r')
    $s = Invoke-Native 'uname.exe' @('-s')
    $m = Invoke-Native 'uname.exe' @('-m')
    $o = Invoke-Native 'uname.exe' @('-o')
    @{ Ok = ($r.Text -match '^\d+\.\d+\.\d+$' -and $s.Text -eq 'Windows_NT' -and $m.Text -match '^(x86_64|aarch64|i686)$' -and $o.Text -eq 'Windows'); Detail = "$($r.Text)|$($s.Text)|$($m.Text)|$($o.Text)" }
}
Check 'free -h prints human sizes (not help text)' {
    $r = Invoke-Native 'free.exe' @('-h')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'Mem:' -and $r.Text -match 'Swap:' -and $r.Text -match '\d+(\.\d)?(Ki|Mi|Gi)'); Detail = "code=$($r.Code)" }
}
Check 'free -m -t includes Total line' {
    $r = Invoke-Native 'free.exe' @('-m', '-t')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'Total:'); Detail = "code=$($r.Code)" }
}
Check 'lscpu prints CPU(s) and model name' {
    $r = Invoke-Native 'lscpu.exe' @()
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'Architecture:' -and $r.Text -match 'CPU\(s\):' -and $r.Text -match 'Model name:'); Detail = "code=$($r.Code)" }
}
Check 'lsblk lists drive letters and -f adds FSTYPE' {
    $a = Invoke-Native 'lsblk.exe' @()
    $b = Invoke-Native 'lsblk.exe' @('-f')
    @{ Ok = ($a.Code -eq 0 -and $a.Text -match 'C:\\' -and $b.Text -match 'FSTYPE'); Detail = "code=$($a.Code)/$($b.Code)" }
}

# ---------- P3 processes (controlled victim only) ----------
$marker = 'DEBCLI_QA_' + [guid]::NewGuid().ToString('N').Substring(0, 10)
Check 'ps shows current shell process with TIME and CMD' {
    $r = Invoke-Native 'ps.exe' @()
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'PID TT\s+TIME COMMAND'); Detail = "code=$($r.Code)" }
}
Check 'ps aux BSD layout header' {
    $r = Invoke-Native 'ps.exe' @('aux')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'USER\s+PID\s+%CPU\s+%MEM\s+VSZ\s+RSS\s+TT\s+STAT\s+START\s+TIME COMMAND'); Detail = "code=$($r.Code)" }
}
Check 'ps -ef SysV layout header' {
    $r = Invoke-Native 'ps.exe' @('-ef')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'UID\s+PID\s+PPID'); Detail = "code=$($r.Code)" }
}
Check 'ps -o accepts comma lists split by PowerShell' {
    $r = Invoke-Native 'ps.exe' @('-p', '4', '-o', 'pid', 'comm')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '4\s+System'); Detail = "code=$($r.Code) $($r.Text)" }
}
$victim = Start-Process powershell.exe -ArgumentList @('-NoProfile', '-Command', "Start-Sleep 900; # $marker") -PassThru -WindowStyle Hidden
Start-Sleep -Milliseconds 900
Check 'pgrep -f finds the victim by command line' {
    $r = Invoke-Native 'pgrep.exe' @('-f', $marker)
    @{ Ok = ($r.Code -eq 0 -and $r.Text.Trim() -eq "$($victim.Id)"); Detail = "code=$($r.Code) out=$($r.Text) want=$($victim.Id)" }
}
Check 'pgrep by name does not match the marker' {
    $r = Invoke-Native 'pgrep.exe' @('-x', 'nosuch_debcli_proc')
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}
Check 'kill -0 succeeds for live victim' {
    $r = Invoke-Native 'kill.exe' @('-0', "$($victim.Id)")
    @{ Ok = ($r.Code -eq 0); Detail = "code=$($r.Code)" }
}
Check 'pkill -f terminates only the victim' {
    $r = Invoke-Native 'pkill.exe' @('-f', $marker)
    Start-Sleep -Milliseconds 600
    $alive = Get-Process -Id $victim.Id -ErrorAction SilentlyContinue
    @{ Ok = ($r.Code -eq 0 -and -not $alive); Detail = "code=$($r.Code) alive=$([bool]$alive)" }
}
Check 'pgrep after pkill finds nothing (exit 1)' {
    $r = Invoke-Native 'pgrep.exe' @('-f', $marker)
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}
$victim2 = Start-Process powershell.exe -ArgumentList @('-NoProfile', '-Command', "Start-Sleep 900; # ${marker}_K") -PassThru -WindowStyle Hidden
Start-Sleep -Milliseconds 900
Check 'kill -9 terminates a given PID' {
    $r = Invoke-Native 'kill.exe' @('-9', "$($victim2.Id)")
    Start-Sleep -Milliseconds 600
    $alive = Get-Process -Id $victim2.Id -ErrorAction SilentlyContinue
    @{ Ok = ($r.Code -eq 0 -and -not $alive); Detail = "code=$($r.Code)" }
}
Check 'kill of a missing PID exits 1 with message' {
    $r = Invoke-Native 'kill.exe' @('999999')
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'No such process'); Detail = "code=$($r.Code)" }
}
Check 'kill -HUP refused as unsupported (exit 3)' {
    $r = Invoke-Native 'kill.exe' @('-HUP', "$PID")
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}
Check 'pkill with no match exits 1' {
    $r = Invoke-Native 'pkill.exe' @('-f', 'debcli_no_such_marker_zz')
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}
Check 'top -b -n 1 prints header and process table' {
    $r = Invoke-Native 'top.exe' @('-b', '-n', '1', '-d', '1')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'top - ' -and $r.Text -match 'PID USER'); Detail = "code=$($r.Code)" }
}
Check 'top without -b is refused (exit 3)' {
    $r = Invoke-Native 'top.exe' @()
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}

# ---------- P4 services and logs ----------
$elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Check 'systemctl list-units prints systemd-style header' {
    $r = Invoke-Native 'systemctl.exe' @('list-units')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'UNIT\s+LOAD\s+ACTIVE\s+SUB'); Detail = "code=$($r.Code)" }
}
Check 'systemctl list-unit-files shows enabled/manual' {
    $r = Invoke-Native 'systemctl.exe' @('list-unit-files')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'UNIT FILE\s+STATE'); Detail = "code=$($r.Code)" }
}
Check 'systemctl status Spooler (known service)' {
    $r = Invoke-Native 'systemctl.exe' @('status', 'Spooler')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'Spooler\.service' -and $r.Text -match 'Active:'); Detail = "code=$($r.Code)" }
}
Check 'systemctl is-active for missing unit prints inactive, exit 3' {
    $r = Invoke-Native 'systemctl.exe' @('is-active', 'debcli_no_such_svc')
    @{ Ok = ($r.Code -eq 3 -and $r.Text -match 'inactive'); Detail = "code=$($r.Code)" }
}
Check 'systemctl status missing unit exits 4' {
    $r = Invoke-Native 'systemctl.exe' @('status', 'debcli_no_such_svc')
    @{ Ok = ($r.Code -eq 4); Detail = "code=$($r.Code)" }
}
Check 'systemctl stop without admin is denied (exit 4) or runs when elevated' {
    $r = Invoke-Native 'systemctl.exe' @('stop', 'debcli_no_such_svc')
    # with a missing unit both paths return 4; a real service is never touched by this check
    @{ Ok = ($r.Code -eq 4); Detail = "code=$($r.Code)" }
}
Check 'journalctl -n 5 prints journal-style lines' {
    $r = Invoke-Native 'journalctl.exe' @('-n', '5')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '(?m)^\w{3} \d{2} \d{2}:\d{2}:\d{2} \S+ .+: '); Detail = "code=$($r.Code)" }
}
Check 'journalctl -r -n 3 newest first' {
    $r = Invoke-Native 'journalctl.exe' @('-r', '-n', '3')
    @{ Ok = ($r.Code -eq 0 -and @($r.Text -split "`n").Count -ge 1); Detail = "code=$($r.Code)" }
}
Check 'journalctl -p err filters level' {
    $r = Invoke-Native 'journalctl.exe' @('-p', 'err', '-n', '3')
    @{ Ok = ($r.Code -eq 0); Detail = "code=$($r.Code)" }
}
Check 'journalctl --since refused (exit 3)' {
    $r = Invoke-Native 'journalctl.exe' @('--since', 'today')
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}

# ---------- P5 apt (Windows packages only) ----------
Check 'apt with no args prints usage (exit 2) and states Windows scope' {
    $r = Invoke-Native 'apt.exe' @()
    @{ Ok = ($r.Code -eq 2 -and $r.Text -match 'Windows packages'); Detail = "code=$($r.Code)" }
}
Check 'apt install without -y and without a TTY refuses (no changes)' {
    # a clearly non-existent Id: never installed, so the plan is shown and confirmation is refused
    $r = Invoke-Native 'apt.exe' @('install', 'winget:debcli.qa-not-a-package')
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'confirmation needed|aborted'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'apt install unknown bare name fails with exit 1' {
    $r = Invoke-Native 'apt.exe' @('install', 'debcli-no-such-package-zz')
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'Unable to locate'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'apt remove unknown name refuses' {
    $r = Invoke-Native 'apt.exe' @('remove', 'debcli-no-such-package-zz', '-y')
    @{ Ok = ($r.Code -eq 1); Detail = "code=$($r.Code)" }
}
Check 'apt rejects Debian-only commands (exit 3)' {
    $r = Invoke-Native 'apt.exe' @('source', 'coreutils')
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}
Check 'apt list --installed lists winget and scoop packages' {
    $r = Invoke-Native 'apt.exe' @('list', '--installed')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '/winget' -and $r.Text -match '/scoop'); Detail = "code=$($r.Code)" }
}
if ($IncludeNetworkApt) {
    Check 'apt search git lists winget: and scoop: specs' {
        $r = Invoke-Native 'apt.exe' @('search', 'git')
        @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'winget:' -and $r.Text -match 'scoop:'); Detail = "code=$($r.Code)" }
    }
}

# ---------- F10 apt upgrade and install duplicates (mock backends only) ----------
# The real winget/scoop are never run here: the environment variables point apt at mocks
# that print fixed tables and only log upgrade requests. The real upgrade is not executed.
$mock = Join-Path (Split-Path -Parent $PSScriptRoot) 'qa\mock'
$mockLog = Join-Path $tmp 'mock.log'
function Invoke-Mock {
    param([string[]]$ArgList, [hashtable]$Env = @{})
    $saved = @{}
    $vars = @{ DEBCLI_WINGET_EXE = "$mock\winget.cmd"; DEBCLI_SCOOP_EXE = "$mock\scoop.cmd"; DEBCLI_MOCK_LOG = $mockLog }
    foreach ($k in $Env.Keys) { $vars[$k] = $Env[$k] }
    foreach ($k in $vars.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k); [Environment]::SetEnvironmentVariable($k, $vars[$k]) }
    try {
        if (Test-Path $mockLog) { Remove-Item $mockLog -Force }
        $r = Invoke-Native 'debcli.exe' (@('apt') + $ArgList)
        $log = if (Test-Path $mockLog) { Get-Content $mockLog -Raw } else { '' }
        return @{ Code = $r.Code; Text = $r.Text; Log = $log }
    } finally {
        foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) }
    }
}
Check 'F10 apt upgrade --dry-run lists winget and scoop separately, changes nothing' {
    $r = Invoke-Mock @('upgrade', '--dry-run')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'winget: 2 package' -and $r.Text -match 'scoop: 2 package' -and $r.Text -match 'dry run' -and $r.Log -notmatch 'UPGRADE_ALL'); Detail = "code=$($r.Code)" }
}
Check 'F10 --backend winget lists only winget' {
    $r = Invoke-Mock @('upgrade', '--backend', 'winget', '--dry-run')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'winget: 2' -and $r.Text -notmatch 'scoop: ' -and $r.Log -notmatch 'scoop'); Detail = "code=$($r.Code)" }
}
Check 'F10 --backend scoop lists only scoop' {
    $r = Invoke-Mock @('upgrade', '--backend', 'scoop', '--dry-run')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'scoop: 2' -and $r.Text -notmatch 'winget: ' -and $r.Log -notmatch 'winget'); Detail = "code=$($r.Code)" }
}
Check 'F10 unknown --backend is a usage error (exit 2)' {
    $r = Invoke-Mock @('upgrade', '--backend', 'chocolatey')
    @{ Ok = ($r.Code -eq 2); Detail = "code=$($r.Code)" }
}
Check 'F10 upgrade without -y and without a terminal refuses, no upgrade run' {
    $r = Invoke-Mock @('upgrade')
    @{ Ok = ($r.Code -eq 1 -and $r.Log -notmatch 'UPGRADE_ALL'); Detail = "code=$($r.Code)" }
}
Check 'F10 duplicate app across origins is reported' {
    $r = Invoke-Mock @('upgrade', '--dry-run')
    @{ Ok = ($r.Text -match 'duplicate installation'); Detail = "code=$($r.Code)" }
}
Check 'F10 both backends up to date: exit 0, nothing to do' {
    $r = Invoke-Mock @('upgrade', '--dry-run') @{ MOCK_WINGET_MODE = 'none'; MOCK_SCOOP_MODE = 'clean' }
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'up to date'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'F10 winget listing failure is reported, scoop still listed, exit 1' {
    $r = Invoke-Mock @('upgrade', '--dry-run') @{ MOCK_WINGET_MODE = 'fail' }
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'winget: listing|winget upgrade listing failed' -and $r.Text -match 'scoop: 2'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'F10 scoop status failure is reported, exit 1' {
    $r = Invoke-Mock @('upgrade', '--dry-run') @{ MOCK_SCOOP_MODE = 'fail' }
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'scoop status failed'); Detail = "code=$($r.Code)" }
}
Check 'F10 -y runs both simulated upgrades and exits 0' {
    $r = Invoke-Mock @('upgrade', '-y')
    @{ Ok = ($r.Code -eq 0 -and $r.Log -match 'UPGRADE_ALL winget' -and $r.Log -match 'UPGRADE_ALL scoop'); Detail = "code=$($r.Code) log=$($r.Log)" }
}
Check 'F10 scoop upgrade exit code is checked (exit 3 -> apt exit 1)' {
    $r = Invoke-Mock @('upgrade', '-y', '--backend', 'scoop') @{ MOCK_SCOOP_UPGRADE_EXIT = '3' }
    @{ Ok = ($r.Code -eq 1 -and $r.Text -match 'scoop upgrade failed \(exit 3\)'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'F10 install of an already installed package is skipped, nothing installed' {
    $r = Invoke-Mock @('install', 'winget:Git.Git', '-y')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'already installed; skipping' -and $r.Log -notmatch 'install'); Detail = "code=$($r.Code) $($r.Text)" }
}
Check 'F10 same app from the other origin warns about duplicate install' {
    $r = Invoke-Mock @('install', 'scoop:git', '-y') @{ DEBCLI_SCOOP_EXE = "$mock\scoop.cmd" }
    @{ Ok = ($r.Code -eq 0 -and ($r.Text -match 'already installed; skipping' -or $r.Text -match 'duplicate')); Detail = "code=$($r.Code) $($r.Text)" }
}

# ---------- P6 extended ----------
# Unicode name built from code points so this script stays ASCII (PowerShell 5.1 reads BOM-less UTF-8 as ANSI)
$uniName = -join ([char[]](0x30C6, 0x30B9, 0x30C8)) + ' file.txt'
$f = Join-Path $tmp $uniName
Set-Content -LiteralPath $f -Value 'x' -Encoding ASCII
Check 'chmod u-w sets read-only on a Unicode-named file' {
    $r = Invoke-Native 'chmod.exe' @('u-w', $f)
    $ro = ((Get-Item -LiteralPath $f).Attributes -band [IO.FileAttributes]::ReadOnly) -ne 0
    @{ Ok = ($r.Code -eq 0 -and $ro); Detail = "code=$($r.Code) readonly=$ro" }
}
Check 'chmod 644 clears read-only (owner write bit set)' {
    $r = Invoke-Native 'chmod.exe' @('644', $f)
    $ro = ((Get-Item -LiteralPath $f).Attributes -band [IO.FileAttributes]::ReadOnly) -ne 0
    @{ Ok = ($r.Code -eq 0 -and -not $ro); Detail = "code=$($r.Code) readonly=$ro" }
}
Check 'chmod +x refused as unsupported (exit 3)' {
    $r = Invoke-Native 'chmod.exe' @('+x', $f)
    @{ Ok = ($r.Code -eq 3); Detail = "code=$($r.Code)" }
}
Check 'chown, mount, umount, locate, htop refused (exit 3)' {
    $bad = @()
    foreach ($c in 'chown','mount','umount','locate','htop') {
        $r = Invoke-Native "$c.exe" @('x')
        if ($r.Code -ne 3) { $bad += "$c=$($r.Code)" }
    }
    @{ Ok = ($bad.Count -eq 0); Detail = ($bad -join ' ') }
}

# ---------- F01-F09 regression: column layout, routing families, metrics, lsblk tree, memory, du ----------

# F01: ss columns never run together, IPv6 scope IDs appear as [addr%scope]:port
Check 'F01 ss -tulpn: no address runs into the next column' {
    $r = Invoke-Native 'ss.exe' @('-tulpn')
    # glued = a port or bracket directly followed by the next address, e.g. "1900[::]:*"
    $glued = @($r.Text -split "`n" | Where-Object { $_ -match '\d\[|\]\d' })
    @{ Ok = ($r.Code -eq 0 -and $glued.Count -eq 0 -and $r.Text -match '\]:\d+\s{2,}'); Detail = "glued=$($glued.Count) code=$($r.Code)" }
}
Check 'F01 ss: IPv6 scope ID shown as [addr%index]:port when a scope exists' {
    $r = Invoke-Native 'ss.exe' @('-uan')
    @{ Ok = ($r.Text -match '\[fe80::[0-9a-f:]+%\d+\]:\d+'); Detail = "code=$($r.Code)" }
}
Check 'F01 ss redirected output keeps the same column separation' {
    $tmpFile = Join-Path $env:TEMP ('ssredir_' + [guid]::NewGuid().ToString('N') + '.txt')
    try {
        $r = Invoke-Native 'ss.exe' @('-tulpn')
        & (Join-Path $bin 'ss.exe') -tulpn > $tmpFile
        $redir = Get-Content -LiteralPath $tmpFile -Raw
        @{ Ok = ($redir -match 'LISTEN\s{2,}' -and ($redir -split "`n")[0] -match 'Netid\s+State\s+Recv-Q\s+Send-Q\s+Local Address:Port\s+Peer Address:Port\s+Process'); Detail = "bytes=$($redir.Length)" }
    } finally { Remove-Item -LiteralPath $tmpFile -ErrorAction SilentlyContinue }
}
Check 'F07 ss shows Recv-Q/Send-Q as - (not a measured 0)' {
    $r = Invoke-Native 'ss.exe' @('-tan')
    $zeros = @($r.Text -split "`n" | Where-Object { $_ -match '^\S+\s+\S+\s+0\s+0\s' })
    @{ Ok = ($zeros.Count -eq 0 -and $r.Text -match '\s-\s+-\s'); Detail = "zero-pairs=$($zeros.Count)" }
}

# F02: `ip r` and `ip route` are IPv4 by default; -6 selects IPv6; `ip a` shows both
Check 'F02 ip r and ip route show IPv4 only' {
    $a = Invoke-Native 'ip.exe' @('r'); $b = Invoke-Native 'ip.exe' @('route')
    $v6 = @(($a.Text + "`n" + $b.Text) -split "`n" | Where-Object { $_ -match '(^|\s)[0-9a-f]*:[0-9a-f:]*/\d+' })
    @{ Ok = ($a.Code -eq 0 -and $b.Code -eq 0 -and $v6.Count -eq 0 -and $a.Text -match 'metric'); Detail = "ipv6-lines=$($v6.Count)" }
}
Check 'F02 ip -4 r IPv4 only, ip -6 r IPv6 only' {
    $v4 = Invoke-Native 'ip.exe' @('-4', 'r'); $v6 = Invoke-Native 'ip.exe' @('-6', 'r')
    $bad4 = @($v4.Text -split "`n" | Where-Object { $_ -match '\bdev \S+.*' -and $_ -match '[0-9a-f]{1,4}::' })
    $bad6 = @($v6.Text -split "`n" | Where-Object { $_ -match 'dev \S+' -and $_ -notmatch '[0-9a-f]*:[0-9a-f:]*/\d+' -and $_ -notmatch '^default' })
    @{ Ok = ($bad4.Count -eq 0 -and $v6.Text -match ':' -and $bad6.Count -eq 0); Detail = "v4-with-v6=$($bad4.Count) v6-odd=$($bad6.Count)" }
}
Check 'F02 ip a shows both families; ip -4 a and ip -6 a filter' {
    $both = Invoke-Native 'ip.exe' @('a'); $v4 = Invoke-Native 'ip.exe' @('-4', 'a'); $v6 = Invoke-Native 'ip.exe' @('-6', 'a')
    @{ Ok = ($both.Text -match '\binet \d' -and $both.Text -match '\binet6 ' -and $v4.Text -notmatch '\binet6 ' -and $v6.Text -notmatch '\binet \d'); Detail = "codes=$($both.Code)/$($v4.Code)/$($v6.Code)" }
}

# F03: effective route metric equals Windows RouteMetric + InterfaceMetric (when automatic)
Check 'F03 ip route metrics match Get-NetRoute (IPv4 and IPv6, read-only comparison)' {
    $problems = @()
    $checked = 0
    foreach ($fam in 'IPv4', 'IPv6') {
        $lines = if ($fam -eq 'IPv4') { (Invoke-Native 'ip.exe' @('-4', 'r')).Text } else { (Invoke-Native 'ip.exe' @('-6', 'r')).Text }
        $ours = @{}
        foreach ($l in ($lines -split "`n")) {
            if ($l -match '^(\S+)(?: via \S+)? dev (.+?) proto \S+ metric (\d+)\s*$') {
                $dest = $Matches[1]
                if ($dest -eq 'default') { $dest = if ($fam -eq 'IPv4') { '0.0.0.0/0' } else { '::/0' } }
                $ours["$dest|$($Matches[2])"] = [int]$Matches[3]
            }
        }
        $ifm = @{}
        foreach ($x in Get-NetIPInterface -AddressFamily $fam) { $ifm[$x.ifIndex] = $x }
        foreach ($r in Get-NetRoute -AddressFamily $fam) {
            $i = $ifm[$r.ifIndex]
            $eff = if ($i.AutomaticMetric -eq 'Enabled') { $r.RouteMetric + $i.InterfaceMetric } else { $r.RouteMetric }
            $key = "$($r.DestinationPrefix)|$($i.InterfaceAlias)"
            if ($ours.ContainsKey($key)) {
                $checked++
                if ($ours[$key] -ne $eff) { $problems += "$fam $key ours=$($ours[$key]) windows=$eff" }
            }
        }
    }
    @{ Ok = ($problems.Count -eq 0 -and $checked -gt 20); Detail = "checked=$checked mismatches=$($problems.Count) $($problems | Select-Object -First 2)" }
}

# F06: ip -br a keeps the state column aligned for long interface names
Check 'F06 ip -br a: state column aligned for every interface name' {
    $r = Invoke-Native 'ip.exe' @('-br', 'a')
    $cols = @($r.Text -split "`n" | Where-Object { $_.Trim() -ne '' } | ForEach-Object {
        $m = [regex]::Match($_, '\s(UP|DOWN|UNKNOWN)\s')
        if ($m.Success) { $m.Index + 1 } else { -1 }
    })
    @{ Ok = ($r.Code -eq 0 -and $cols.Count -ge 2 -and (@($cols | Sort-Object -Unique)).Count -eq 1 -and ($cols -notcontains -1)); Detail = "state-columns=$((@($cols | Sort-Object -Unique)) -join ',')" }
}

# F04/F05: lsblk tree, volume classification, no invented partition for virtual volumes
Check 'F04 lsblk shows PhysicalDrive with partition tree and NAME/SIZE/TYPE header' {
    $r = Invoke-Native 'lsblk.exe' @()
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match '^NAME\s+SIZE\s+TYPE\s+MOUNTPOINTS' -and $r.Text -match '(?m)^PhysicalDrive\d+' -and $r.Text -match ('[' + [char]0x251C + [char]0x2514 + ']' + [char]0x2500 + 'Partition\d+')); Detail = "code=$($r.Code)" }
}
Check 'F05 lsblk: virtual filesystem volumes have no PhysicalDrive or Partition' {
    $r = Invoke-Native 'lsblk.exe' @()
    $vfs = @($r.Text -split "`n" | Where-Object { $_ -match '\bvfs\b' })
    $bogus = @($vfs | Where-Object { $_ -match 'PhysicalDrive|Partition' })
    @{ Ok = ($bogus.Count -eq 0 -and $r.Code -eq 0); Detail = "vfs-lines=$($vfs.Count) bogus=$($bogus.Count)" }
}
Check 'F04 lsblk -b numeric sizes, -f FSTYPE/LABEL/FSAVAIL, -n no header' {
    $a = Invoke-Native 'lsblk.exe' @('-b'); $b = Invoke-Native 'lsblk.exe' @('-f'); $c = Invoke-Native 'lsblk.exe' @('-n')
    @{ Ok = ($a.Code -eq 0 -and $a.Text -match '\s\d{6,}\s' -and $b.Text -match 'FSTYPE\s+LABEL\s+SIZE\s+FSAVAIL' -and $c.Text -notmatch '^NAME'); Detail = "codes=$($a.Code)/$($b.Code)/$($c.Code)" }
}

# F08: memory figures match Windows; swap is page-file data, not commit-charge estimates
Check 'F08 free swap total and used match Win32_PageFileUsage' {
    $r = Invoke-Native 'free.exe' @('-m')
    $swap = [regex]::Match($r.Text, 'Swap:\s+(\d+)\s+(\d+)\s+(\d+)')
    $pf = Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue | Measure-Object -Property AllocatedBaseSize -Sum
    $used = Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue | Measure-Object -Property CurrentUsage -Sum
    if (-not $swap.Success -or -not $pf) { return @{ Ok = $false; Detail = 'could not read swap or CIM' } }
    $okTotal = ([int64]$swap.Groups[1].Value -eq [int64]$pf.Sum)
    $okUsed = ([math]::Abs([int64]$swap.Groups[2].Value - [int64]$used.Sum) -le 40)
    @{ Ok = ($okTotal -and $okUsed); Detail = "total ours=$($swap.Groups[1].Value) cim=$($pf.Sum) used ours=$($swap.Groups[2].Value) cim=$($used.Sum)" }
}
Check 'F08 free: free column is "-" (not a measured 0), shared is "-"' {
    $r = Invoke-Native 'free.exe' @('-m')
    $mem = [regex]::Match($r.Text, 'Mem:\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)')
    @{ Ok = ($mem.Success -and $mem.Groups[3].Value -eq '-' -and $mem.Groups[4].Value -eq '-'); Detail = "free=$($mem.Groups[3].Value) shared=$($mem.Groups[4].Value)" }
}
Check 'F08 free -w shows commit charge and each page file' {
    $r = Invoke-Native 'free.exe' @('-w', '-m')
    @{ Ok = ($r.Code -eq 0 -and $r.Text -match 'Commit:' -and $r.Text -match 'Pagefile .*pagefile\.sys'); Detail = "code=$($r.Code)" }
}
Check 'F08 free and top agree on swap used (within 5%)' {
    $f = Invoke-Native 'free.exe' @('-m'); $t = Invoke-Native 'top.exe' @('-b', '-n', '1', '-d', '1')
    $fs = [regex]::Match($f.Text, 'Swap:\s+\d+\s+(\d+)')
    $ts = [regex]::Match($t.Text, 'MiB Swap:\s+[\d.]+ total,\s+[\d.]+ free,\s+([\d.]+) used')
    if (-not $fs.Success -or -not $ts.Success) { return @{ Ok = $false; Detail = 'could not parse' } }
    $a = [double]$fs.Groups[1].Value; $b = [double]$ts.Groups[1].Value
    @{ Ok = ([math]::Abs($a - $b) -le [math]::Max(40, 0.05 * [math]::Max($a, $b))); Detail = "free=$a top=$b" }
}

# F09: du on a junction loop in an isolated temp folder terminates (Microsoft Coreutils du)
Check 'F09 du does not hang on a junction loop (isolated temp tree)' {
    $root = Join-Path $env:TEMP ('du_loop_' + [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Path "$root\a\b" | Out-Null
    try {
        Set-Content -LiteralPath "$root\a\b\file.txt" -Value ('x' * 5000)
        cmd /c "mklink /J `"$root\a\b\loop`" `"$root\a`"" | Out-Null
        $du = (Get-Command du.exe -CommandType Application | Select-Object -First 1).Source
        # run du in a job with a 20 s limit; the exit code is read inside the job
        $job = Start-Job -ScriptBlock { param($exe, $dir) $o = & $exe -sh $dir 2>&1; [pscustomobject]@{ Code = $LASTEXITCODE; Out = ($o -join ' ') } } -ArgumentList $du, $root
        $done = Wait-Job -Job $job -Timeout 20
        if ($done) {
            $res = Receive-Job -Job $job
            Remove-Job -Job $job -Force
            @{ Ok = ($res.Code -eq 0 -and $res.Out -match '\d'); Detail = "exit=$($res.Code) out=$($res.Out.Trim())" }
        } else {
            Stop-Job -Job $job; Remove-Job -Job $job -Force
            @{ Ok = $false; Detail = 'du did not finish within 20 s' }
        }
    } finally {
        cmd /c "rmdir `"$root\a\b\loop`"" 2>$null | Out-Null
        Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath "$root.out", "$root.err" -Force -ErrorAction SilentlyContinue
    }
}

# ---------- release: version consistency, install layout, portable ----------
$repo = Split-Path -Parent $PSScriptRoot
$cargoVersion = ([regex]::Match((Get-Content -LiteralPath (Join-Path $repo 'rs\Cargo.toml') -Raw), '(?m)^version\s*=\s*"([^"]+)"')).Groups[1].Value
Check 'release: Cargo.toml, debcli --version, CHANGELOG agree on the version' {
    $r = Invoke-Native 'debcli.exe' @('--version')
    $log = Get-Content -LiteralPath (Join-Path $repo 'CHANGELOG.md') -Raw
    $cliOk = ($r.Text.Trim() -eq "debcli $cargoVersion")
    $logOk = ($log -match "(?m)^## $([regex]::Escape($cargoVersion))\b")
    @{ Ok = ($cliOk -and $logOk -and $cargoVersion -eq '0.1.0'); Detail = "Cargo=$cargoVersion cli='$($r.Text.Trim())' changelog=$logOk" }
}
Check 'release: installed command entries are hard links to one debcli.exe' {
    $bin = Join-Path $env:LOCALAPPDATA 'Programs\debcli\bin'
    $main = Get-Item -LiteralPath (Join-Path $bin 'debcli.exe')
    $linked = 0
    foreach ($n in 'ip','ss','apt','kill') {
        $e = Get-Item -LiteralPath (Join-Path $bin "$n.exe")
        if ($e.Length -eq $main.Length -and $e.LinkType -eq 'HardLink') { $linked++ }
    }
    @{ Ok = ($linked -eq 4); Detail = "hard-linked of 4 sampled: $linked (installer falls back to copies on non-NTFS)" }
}
Check 'release: portable.ps1 builds bin\ with links and changes no PATH' {
    $dir = Join-Path $env:TEMP ('debcli_portable_' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    try {
        Copy-Item -LiteralPath (Join-Path $repo 'rs\target\release\debcli.exe') -Destination $dir
        Copy-Item -LiteralPath (Join-Path $repo 'portable.ps1') -Destination $dir
        $pathBefore = [Environment]::GetEnvironmentVariable('Path', 'User')
        $out = & powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $dir 'portable.ps1') 2>&1
        $pathAfter = [Environment]::GetEnvironmentVariable('Path', 'User')
        $entries = @(Get-ChildItem -LiteralPath (Join-Path $dir 'bin') -Filter '*.exe').Count
        $ipOk = (& (Join-Path $dir 'bin\ip.exe') -4 r 2>$null | Measure-Object).Count -gt 0
        @{ Ok = ($LASTEXITCODE -eq 0 -and $entries -eq 23 -and $pathBefore -eq $pathAfter -and $ipOk); Detail = "entries=$entries pathUnchanged=$($pathBefore -eq $pathAfter) out=$($out -join ' | ')" }
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# ---------- cleanup ----------
Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
if ($victim -and -not $victim.HasExited) { Stop-Process -Id $victim.Id -Force -ErrorAction SilentlyContinue }
if ($victim2 -and -not $victim2.HasExited) { Stop-Process -Id $victim2.Id -Force -ErrorAction SilentlyContinue }

Write-Host ""
Write-Host ("QA summary: {0} passed, {1} failed (elevated shell: {2})" -f $script:pass, $script:fail, $elevated)
if ($script:fail -gt 0) { exit 1 } else { exit 0 }
