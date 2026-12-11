# debcli compatibility notes

[日本語](COMPATIBILITY.md) | **English**

Reference for which Linux CLI behaviours debcli reproduces on Windows, which it approximates,
and which it refuses. Exit codes follow the debcli convention:

| code | meaning |
|-----:|---------|
| 0 | success |
| 1 | failure, or "no match" for pgrep/pkill |
| 2 | usage error |
| 3 | not supported on Windows (refused on purpose) |
| 4 | needs administrator rights, or the unit does not exist (systemctl) |

Errors go to stderr; data goes to stdout.

## Existing tools kept as they are

| Command | Provider | Notes |
|---|---|---|
| `ls`, `cat`, `pwd`, `df`, `grep` | Microsoft Coreutils (`C:\Program Files\coreutils\bin`) | `ls`, `cat`, `pwd` are overridden in PowerShell (see *Profile*). |
| `sed` | Scoop `sed` 4.9 | GNU sed. |
| `awk` | Scoop `gawk` 5.4.2 | GNU awk. |
| `less` | Scoop `less` 710 | |
| `wget` | Scoop `wget` 1.25.0 | Overrides PowerShell's `wget` alias. |
| `curl` | Windows `curl.exe` (System32) | Overrides PowerShell's `curl` alias. |
| `dig` | Scoop `bind` 9.16.50 | |

### grep (not replaced)

The Coreutils `grep.exe` reports `grep 0.2.0` (Microsoft's Rust implementation), not GNU grep 3.x.
Differences that matter in practice:

- `grep --version` text differs; options such as `-E`, `-P`, `-o`, `-r`, `-n`, `-i`, `-w` are
  expected to work but this build was not audited option by option.
- PCRE (`grep -P`) is not guaranteed.

To get GNU grep, install Scoop's `grep` package and put it before Coreutils on PATH. The
decision was to keep the existing tool as instructed.

### du (Microsoft Coreutils; not reimplemented) (F09)

`du` is provided by Microsoft Coreutils and is **not** part of debcli. Findings from isolated tests:

- **Junction loops do not hang it.** In a temp tree with a junction back to its parent, `du -sh`
  finished at once and counted each real file once (junctions are not followed by default).
  Use `du -L` only when you need to follow symlinks: that option is the one that can loop.
- **Time scales with the number of files, not the size.** On the test machine `du -sh` on an
  856 MB project tree took 9.4 s. On a 1.1 GB Cargo registry (many small files) it took 334 s.
  A home directory (AppData, OneDrive, ownCloud, Rustup/Cargo, repositories) can take far longer.
- **Workarounds**: run `du` per directory (`du -sh .\repo`, `du -d 1 -h C:\Users\<you>`), skip
  the sync and cache folders, and run it from an elevated or idle shell when scanning large trees.
- **Cloud placeholders**: `du` reads metadata, not file contents, so it does not download content
  in normal use. The effect of OneDrive "Files On-Demand" placeholders on a full-tree scan has not
  been measured here (manual QA).
- Whether a hang is a Coreutils bug or a debcli bug: debcli has no `du`, so a `du` problem is a
  Coreutils issue. The QA suite runs a junction-loop test (F09) to catch regressions in that tool.

### df (Windows output accepted)

`df` prints Windows volume identifiers (`\\?\Volume{GUID}\`) in the Filesystem column and
drive roots in the Mounted-on column. Sizes are 1K blocks like GNU df.

## debcli commands

Every command accepts `--help`. Command names are also available as `debcli COMMAND ...`.

### ip (P1)

| Form | Status |
|---|---|
| `ip a`, `ip addr`, `ip addr show`, `ip addr show dev NAME` | implemented, iproute2 layout |
| `ip -4 …`, `ip -6 …` | implemented (family filter) |
| `ip -br a`, `ip -brief …` | implemented |
| `ip link`, `ip l`, `ip -br l` | implemented (no qdisc/qlen/group fields) |
| `ip r`, `ip route`, `ip -4 r` | IPv4 routes only (iproute2 default, F02); `ip -6 r` shows IPv6 routes |
| `ip neigh`, `ip n` | implemented; states FAILED/INCOMPLETE/PROBE/DELAY/STALE/REACHABLE/PERMANENT |
| `ip add/del/set/change/replace/flush/up/down …` | **refused (exit 3)**: use `Set-NetIPAddress`, `New-NetRoute`, `netsh` |
| `ip -o`, `ip -j`, `ip -s`, `ip -d` | refused (exit 3) |

Differences:

- Interface names are Windows friendly names (`Wi-Fi`, `Loopback Pseudo-Interface 1`,
  `vEthernet (WSL (Hyper-V firewall))`). They can contain spaces, so `ip -br` output is a table
  whose columns are sized from the data (F06) and not whitespace-separated. Names are never truncated.
  Column widths use display width, so wide (CJK) characters align.
- `scope` in `ip a` is derived from the address (host/link/global) as iproute2 does. `brd` is
  computed from the prefix. Lifetimes come from the adapter (`forever` for infinite).
- **Routes (F03).** `metric` is the *effective* metric: when the interface has automatic metric
  enabled, Windows selects a route by RouteMetric + InterfaceMetric; the value printed is that sum
  (read from MIB_IPFORWARD_ROW2 and GetIpInterfaceEntry). Linux `metric` is the route priority, and the
  comparison rule (lower wins) is the same. Verified against `Get-NetRoute` for every route
  (IPv4 and IPv6) in the QA suite.
- **Route `proto`** is the Windows MIB_IPFORWARD_PROTO number, printed as measured (for example `2`
  = local, `3` = netmgmt). It is not translated into Linux names such as `kernel` or `static`,
  because that mapping was an estimate.
- **Route `scope` and `src` are not printed.** Windows does not report them per route, and deriving
  them would present estimates as measured values. Linux `ip r` lines therefore have fewer fields.

### ss (P1)

`ss [-t] [-u] [-l] [-a] [-n] [-p] [-4] [-6] [-H]` (combined flags like `-tulpn` work).

- Data from the IP Helper owner-PID tables, so the owning process is always known.
- Default (no `-l`/`-a`): non-listening TCP plus all UDP. `-l` listening only; `-a` everything.
- `Recv-Q` and `Send-Q` print `-`. Windows' owner-PID table does not expose them, so they are not
  printed as a measured `0`. This is the main difference from Linux `ss`.
- The file descriptor is shown as `fd=-` (Windows has no per-process fd numbers).
- IPv6 addresses with a scope are printed as `[addr%SCOPE]:port`, where SCOPE is the Windows
  interface index (not the interface name). Example: `[fe80::1b52:7cd0:9e04:4513%45]:1900`.
- Column widths are computed from the content (F01). Columns are separated by at least two spaces,
  also when output is redirected to a file or pipe. Long IPv6 addresses and long process names are
  never truncated or run into the next column.
- Addresses are always numeric; `-n` is accepted and implied (no service-name lookup).
- UDP state is `UNCONN`; the peer for UDP is `0.0.0.0:*` / `[::]:*`.
- Not implemented: `-e`, `-s` summary, filters such as `state`, `dport`, `sport`.

### ifconfig (P1)

`ifconfig [-a] [IFACE]`. net-tools layout (`flags=NNNN<...>  mtu`, `inet`, `netmask`,
`broadcast`, `inet6 … prefixlen … scopeid`, `ether`).

- Packet counters (RX/TX) are not printed. `txqueuelen` is printed as `0`.
- Changing interface state (`ifconfig IF up/down`, `ifconfig IF addr …`) is not supported.

### traceroute (P1)

`traceroute [-m MAX_TTL] [-q PROBES] [-w SECONDS] [-n] HOST`

- ICMP echo with increasing TTL (`IcmpSendEcho`). IPv4 only.
- No reverse DNS (hops are printed as addresses); `-n` is accepted and has no visible effect.
- Round-trip times are whole milliseconds (`Windows` reports integers), printed `N ms`.
- Payload is 32 bytes; the header line says so (Linux prints `60 byte packets`).
- UDP probes (`-U`), TCP (`-T`), and `-I` are not supported.

### uname (P2)

`uname [-a] [-s] [-n] [-r] [-v] [-m] [-o] [--all]`

- `-s` → `Windows_NT`; `-o` → `Windows`; `-r` → NT version from `RtlGetVersion`, e.g. `10.0.26200`.
- `-v` → `#<build>`. `-m` → native architecture (`x86_64`, `aarch64`, `i686`).
- `-n` → `COMPUTERNAME`. No Linux kernel version is ever printed.

### free (P2)

`free [-b|-k|-m|-g|-h] [-t] [-w] [-s N] [-c N]`. `-h` means human-readable (not help), as on Linux.
`-w` adds Windows-only rows (commit charge and each page file).

Every value comes from a Windows API. A value Windows does not provide is printed as `-`; it is never
printed as a measured `0` (F08).

| Column | Source | Notes |
|---|---|---|
| total | GlobalMemoryStatusEx (installed RAM) | |
| used | total − available | |
| free | **`-`** | Windows' strict free list needs administrator rights to read |
| shared | **`-`** | no Windows equivalent |
| buff/cache | GetPerformanceInfo `SystemCache` ("Cache Bytes") | includes standby pages |
| available | GlobalMemoryStatusEx `ullAvailPhys` | Windows "Available" (free + standby + zeroed) |
| Swap total / used / free | NtQuerySystemInformation(SystemPagefileInformation) | the page files themselves, with measured in-use pages |

Swap is **not** derived from commit figures. An earlier estimate (commit charge minus RAM) overstated
usage by roughly a factor of twelve on the test machine; the page-file records were verified against
`Win32_PageFileUsage` (allocated size, in-use and peak).

`free -w`: `Commit:` row (charge, headroom, limit from GetPerformanceInfo) and one line per page file.

Consistency: `top` reads the same source, so `top`'s MiB figures match `free -m` within sampling
time (checked in QA).

### lscpu (P2)

Architecture, CPU(s), on-line list, vendor, model name, threads per core, cores per socket,
sockets, NUMA node count, max MHz (registry `~MHz`), and cache sizes (L1d/L1i/L2/L3).

- No CPU lists per NUMA node, no vulnerability section, no virtualization flags.

### lsblk (P2)

`lsblk [-b] [-f] [-p] [-n]`: a tree of physical disks with their partitions, plus volumes that are not
on a physical disk (F04).

```text
NAME                              SIZE  TYPE  MOUNTPOINTS
PhysicalDrive0                       -  disk
└─(partition table not readable)     -  -     administrator rights required
   ├─Partition1                   260M  part
   ├─Partition3                   1.8T  part            C:\
G:                                400G  vfs             G:\
```

- **Disk identity** (model, bus, removable) is read without administrator rights. The disk size needs
  read access, so it prints `-` for a normal user.
- **Partition table**: IOCTL_DISK_GET_DRIVE_LAYOUT_EX needs administrator rights. Without them the disk
  line says `administrator rights required`. Partitions are then listed only where a volume exists on
  them (number and size from the volume's extents). Partitions without a volume (MSR, unlettered
  recovery) are not shown. With administrator rights the full GPT/MBR table is read, including the
  partition type names (EFI System, Microsoft Reserved, Basic data, Windows Recovery).
- **Partition numbers** come from IOCTL_DISK_GET_PARTITION_INFO_EX on the volume (numbers start at 1;
  a 0 is treated as "not a partition").
- **TYPE values**: `disk` (physical disk), `part` (partition), `vdisk` (virtual disk: a Windows
  extension, from the bus type), `removable` (Windows extension), `vfs` (virtual filesystem: a
  volume with no physical extent, for example a cloud-sync drive), `net` (network), `rom`, `ram`,
  `other`.
- **No invented devices**: a virtual volume never gets a PhysicalDrive or Partition number.
- `-b` raw bytes; `-f` adds FSTYPE, LABEL, SIZE, FSAVAIL, FSUSE% for each partition or volume;
  `-p` adds PARTTYPE (partition type names and the disk's partition style); `-n` omits the header.
- A footnote line explains `-` whenever it stands for "needs administrator rights or not reported".

### ps (P3)

Three layouts plus `-o`:

- `ps` (no options): processes of this terminal: the shell's ancestor chain (stopping before
  `explorer`) and its direct children. Columns `PID TT TIME CMD`.
- `ps aux`: BSD layout, all processes. Columns `USER PID %CPU %MEM VSZ RSS TT STAT START TIME COMMAND`.
- `ps -e`, `-A`, `-ef`: SysV layout. Columns `UID PID PPID C STIME TT TIME CMD`.
- `-p PID[,PID…]`, `-C NAME[,NAME…]`, `-o FIELDS` (`pid ppid user comm args pcpu pmem vsz rss stime time sess`).
  PowerShell splits `pid,comm` into two arguments; ps re-joins them.

Semantics:

- `USER` is the token owner; `?` when Windows denies access (system processes).
- `%CPU` is the lifetime average (procps definition): CPU time over elapsed time, 100 = one CPU.
- `VSZ` is the commit charge (private bytes), `RSS` the working set, both in KiB.
- `TT` is always `?` and `STAT` is always `-`: Windows has no tty or process-state equivalent.
- `COMMAND`/`args` is the real command line (from the PEB) when readable; otherwise the image path.
  Command lines of 32-bit processes and of processes owned by other users are often unreadable,
  and then the image path is shown.
- `START`/`STIME` are local `HH:MM`.

### pgrep / pkill (P3)

`pgrep [-f] [-x] [-i] [-v] [-l] [-n] [-o] [-u USER] PATTERN`,
`pkill [-SIG] [-f] [-x] [-i] [-v] [-n] [-o] [-u USER] PATTERN`.

- Patterns are regular expressions (Rust `regex` syntax, close to procps for common use).
- Default match: short executable name (`svchost`, no `.exe`). `-f`: full command line.
- The running pgrep/pkill process never matches itself.
- pkill signals: `TERM` (default) and `KILL` only; other signals are refused (exit 3).

### kill (P3)

`kill [-s SIG | -SIG] PID…`, `kill -l`. Signals: `TERM`, `KILL`, `0`.

- **TERM and KILL both force termination** (`TerminateProcess`). Windows has no catchable TERM,
  so processes cannot clean up. This is documented, not hidden.
- Signal 0 checks that the process exists (same as Linux).
- HUP, INT, USR1, … are refused with exit 3.
- Killing processes owned by other users or by services needs an elevated shell (exit 1 with
  "Operation not permitted").

### top (P3)

Batch mode only: `top -b [-n N] [-d SECONDS] [-o cpu|mem|pid] [-c] [-p PIDS]`.
Interactive (curses) mode is refused with exit 3 (`Use: top -b -n 1`).

- Header: time, uptime, `load average: n/a` (Windows has no load average), task count,
  `%Cpu(s)` busy/idle from `GetSystemTimes`, memory and swap in MiB.
- `%CPU` per process over the sampling interval (two samples), per logical CPU like procps.
- `PR`, `NI`, `SHR`, `S` print `-`.
- Memory (F08): the same readings as `free`. `free` in `MiB Mem` is `-`, `buff/cache` is the system
  cache, `avail Mem` is Windows' available memory, and `MiB Swap` is the measured page-file usage.

### systemctl (P4)

Windows services are the units. The unit name is the service short name (the registry key);
`.service` is optional.

| Command | Status |
|---|---|
| `list-units [--all] [-a]` | implemented; default shows running/starting services; `--all` shows every service |
| `list-unit-files` | implemented; state from start type: `enabled` (auto/boot/system), `manual` (demand), `disabled` |
| `status UNIT` | implemented (state, `Loaded`, `Active`, `Main PID`); exit 3 when not active |
| `is-active UNIT` | implemented; prints `active`, `inactive`, `failed`, `activating`, `deactivating`, `paused` |
| `is-enabled UNIT` | implemented; prints `enabled`, `manual`, `disabled`; exit 0 only for enabled |
| `start/stop/restart UNIT` | implemented; **needs an elevated shell** (exit 4 otherwise); restart waits up to 30 s |
| `enable/disable UNIT` | implemented as start type auto / disabled; **needs an elevated shell** |
| `daemon-reload` | accepted as a no-op |

Differences: no targets, timers, sockets, mounts, dependencies, or `journalctl -u` unit scoping
through systemd. `is-active` for a missing unit prints `inactive` and exits 3 (systemd behaviour).
`status` for a missing unit exits 4 with `Unit X.service could not be found.`

### journalctl (P4)

Reads a Windows Event Log channel (default `System`) with `EvtQuery`/`EvtNext`/`EvtRender`.

- Output: `Mon DD HH:MM:SS HOST Provider[pid]: message` (local time). The pid is the event's
  ExecutionProcessID. The message is the joined EventData values (rendered message text is
  not loaded, because it needs publisher metadata).
- `-n N`, `-r`, `-f` (poll every 2 s), `-u UNIT` (provider name or text contains UNIT),
  `-p PRIORITY` (`emerg`…`debug` or 0–7 mapped to Windows levels 1–5), `--channel NAME`.
- `--no-pager`, `-q`, `--no-hostname` are accepted.
- Refused (exit 3): `--since`, `--until`, `-b`, `-k`, `-o FORMAT`. Use `Get-WinEvent` for time ranges.
- `-u` is not a true unit filter: systemd units do not exist; the filter is a text match.
- The Security channel needs an elevated shell.

### apt (P5): Windows packages only

`apt` manages packages through **winget** and **Scoop**. It never installs Debian packages or
Linux binaries. `apt` in this environment means "Windows package manager frontend".

| Command | Status |
|---|---|
| `apt update` | `winget source update` + `scoop update` |
| `apt search TERM…` | both origins; results shown as `winget:<Id>` / `scoop:<name>` |
| `apt show ORIGIN:ID` | `winget show --id … --exact` or `scoop info` |
| `apt list [--installed]` | installed packages from both origins (MSIX/Store entries skipped) |
| `apt install SPEC…` | plan, then confirmation (`-y` or a typed `y`) |
| `apt remove|purge SPEC…` | plan, then confirmation; `winget uninstall --id … --exact` / `scoop uninstall` |
| `apt upgrade [--backend winget\|scoop\|all] [--dry-run]` | lists what each selected backend can upgrade (winget: `winget upgrade`; Scoop: `scoop status`), reports a package installed from both origins, confirms, then runs each backend's own upgrade (`winget upgrade --all`, `scoop update *`). Each backend's exit code is checked on its own: winget's "no applicable update" code counts as success, Scoop uses 0. `--dry-run` lists and changes nothing. |
| `apt download`, `apt source`, `apt build-dep` | refused (exit 3) |

Safety rules:

- A spec must carry its origin (`winget:Git.Git`, `scoop:git`) or be a bare name that matches
  **exactly one** package across both origins. Ambiguous names stop with the candidate list.
- Without a terminal and without `-y`, install/remove/upgrade refuse (no changes are made).
- Scoop operations run through `powershell.exe` with a whitelist of argument characters.
- `install` skips a package already installed from the same origin. A package already installed
  from the other origin is installed anyway after a warning ("creates a duplicate").
- `upgrade` reports an application that is upgradable from both origins as a duplicate
  installation, and lists both.

For testing, two environment variables replace the backends: `DEBCLI_WINGET_EXE` and
`DEBCLI_SCOOP_EXE` point at another executable (a `.cmd`/`.bat` file runs through `cmd.exe`).
The QA suite uses this to exercise `apt upgrade` without running a real upgrade.

Differences: no dependency resolution beyond what winget/Scoop do; no `apt-cache policy`,
`apt-file`, or repository configuration; `apt list` shows installed packages only.

### chmod (P6)

- Supported: `u+w`, `u-w`, `+w`, `-w`, `ug+w`, `a-w`, and octal modes (`644`, `0755`).
  They set or clear the **read-only** attribute (`FILE_ATTRIBUTE_READONLY`). Owner-write
  semantics are the closest Windows equivalent.
- `g±w` / `o±w` are accepted as no-ops (no Windows meaning).
- Read, execute, and ACL bits (`+x`, `r`, `chmod 600` on ACLs) are refused (exit 3). Use `icacls`.
- `-R` and `-v` are supported.

### chown, mount, umount, locate, htop (P6): refused (exit 3)

- `chown`: owners are SIDs. Use `icacls /setowner`.
- `mount`, `umount`: use `mountvol`, `subst`, or Disk Management.
- `locate`: there is no file database. Use Windows Search or `Get-ChildItem -Recurse`.
- `htop`: no interactive TUI. Use `top -b -n 1`.

## PowerShell profile integration

The installer adds one managed block to each PowerShell profile (Windows PowerShell 5.1 and
PowerShell 7 when `pwsh` exists). The block loads `debcli-compat.ps1`, which replaces only
the aliases listed in `config\debcli.json` under `aliasOverrides`:

| Alias | Replaced by | Effect on PowerShell scripts |
|---|---|---|
| `ls` | `ls.exe` (Coreutils) | `ls` no longer returns objects; use `Get-ChildItem` |
| `cat` | `cat.exe` (Coreutils) | `cat` no longer returns objects; use `Get-Content` |
| `pwd` | `pwd.exe` (Coreutils) | `pwd` prints text |
| `wget` | `wget.exe` (Scoop) | `wget` no longer calls `Invoke-WebRequest` |
| `curl` | `curl.exe` (System32) | `curl` no longer calls `Invoke-WebRequest` |
| `ps` | `ps.exe` (debcli) | `ps` no longer returns objects; use `Get-Process` |
| `kill` | `kill.exe` (debcli) | `kill` no longer calls `Stop-Process` |

Remove a name from `aliasOverrides` to keep the PowerShell cmdlet for it. `uninstall.ps1`
removes the block, and the aliases come back in new shells.

Other PowerShell aliases (`sleep`, `man`, `diff`, `gc`, …) are not touched.

## Known limitations (summary)

1. Interactive full-screen tools (`top` without `-b`, `htop`) are not provided.
2. Process signals other than TERM/KILL do not exist on Windows.
3. Some numbers are approximations documented above (`%CPU` lifetime, VSZ as commit, traceroute
   milliseconds, ss fd).
4. Privileged operations (service control, enable/disable, killing other users' processes,
   Security log) need an elevated shell. debcli never requests elevation itself.
5. Linux paths are not translated (`/mnt/c` etc. are not supported, by design).
