# Architecture

[日本語](ARCHITECTURE.md) | **English**

debcli is one native Windows executable, `debcli.exe`, that behaves as many Linux commands.
The PowerShell layer only installs, configures and diagnoses it.

## Layers

```
PowerShell layer (install / profile / doctor)      Native layer (debcli.exe)
-------------------------------------------        ---------------------------------------------
install.ps1, uninstall.ps1, update.ps1             main.rs     argv[0] / subcommand dispatch
doctor.ps1, build.ps1, package.ps1, portable.ps1   cmd/mod.rs  command table (name, entry, summary)
lib/common.ps1   profile block, PATH, encoding     cmd/*.rs    one module per command
share/debcli-compat.ps1   alias overrides          net.rs      IP Helper: adapters, routes, neighbours
config/debcli.default.json                         procs.rs    toolhelp snapshot, per-process details
                                                   util.rs     exit codes, UTF-16, sizes, handles
```

## Dispatch

`main.rs` reads `argv[0]`. The file stem (lower-cased) selects the command:

- `ip.exe` → `ip`, run with the remaining arguments.
- `debcli.exe ip …` → the first argument selects the command.
- `debcli.exe list` prints the command names, which the installer uses to create one entry
  per command.

`cmd::COMMANDS` is the single table of (name, entry point, summary). Each entry point has the
signature `fn(prog: &str, args: &[String]) -> i32`, so every command reports its own name in
messages and returns its own exit code.

Exit codes are shared (`util.rs`): 0 ok, 1 failure or "no match", 2 usage, 3 unsupported on
Windows, 4 needs administrator rights or the unit does not exist.

A panic hook turns a closed stdout pipe (`ps | head`) into a quiet exit 0, as on Linux.

## Windows API access

Commands use the Win32 API directly through `windows-sys` (no PowerShell or external process in
the normal path). Shared access patterns:

| Need | Module | APIs |
|---|---|---|
| adapters, addresses, MAC, MTU | `net.rs` | GetAdaptersAddresses |
| routes, neighbours | `net.rs` | GetIpForwardTable2, GetIpNetTable2 |
| TCP/UDP owner table | `cmd/ss.rs` | GetExtendedTcpTable, GetExtendedUdpTable (parsed as raw rows) |
| ICMP hops | `cmd/traceroute.rs` | IcmpCreateFile, IcmpSendEcho |
| process list | `procs.rs` | CreateToolhelp32Snapshot |
| owner, CPU and memory per process | `procs.rs` | OpenProcess, OpenProcessToken, GetProcessTimes, GetProcessMemoryInfo |
| command line of a process | `procs.rs` | NtQueryInformationProcess, ReadProcessMemory (PEB, x64 same-bitness) |
| kill | `cmd/kill.rs` | TerminateProcess |
| memory, CPU topology | `cmd/free.rs`, `cmd/lscpu.rs` | GlobalMemoryStatusEx, GetLogicalProcessorInformationEx |
| NT version | `cmd/uname.rs` | RtlGetVersion (via GetProcAddress on ntdll) |
| volumes | `cmd/lsblk.rs` | GetLogicalDriveStringsW, GetDiskFreeSpaceExW, GetVolumeInformationW |
| services | `cmd/systemctl.rs` | OpenSCManagerW, EnumServicesStatusExW, Start/Control/ChangeServiceConfig |
| event log | `cmd/journalctl.rs` | EvtQuery, EvtNext, EvtRender (XML) |
| read-only attribute | `cmd/extended.rs` | GetFileAttributesW, SetFileAttributesW |
| interface metric (route metric) | `net.rs` | GetIpInterfaceEntry (MIB_IPINTERFACE_ROW) |
| memory and page files | `mem.rs` | GlobalMemoryStatusEx, GetPerformanceInfo, NtQuerySystemInformation(SystemPagefileInformation) |
| disks, partitions, volumes | `storage.rs` | CreateFileW (query-only handles), DeviceIoControl: IOCTL_STORAGE_QUERY_PROPERTY, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_DISK_GET_DRIVE_LAYOUT_EX (admin), IOCTL_DISK_GET_PARTITION_INFO_EX, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS; FindFirstVolume, GetVolumePathNamesForVolumeName |

Table output: `util::render_table` / `util::render_rows` compute column widths from the content
with terminal display width (unicode-width), separate columns by at least two spaces, and never
truncate. `ss`, `ip -br`, and `lsblk` use it, so redirected output has the same layout as a console.

Pointers from the Win32 API are wrapped in `util::Handle` (closed on drop) or converted to owned
Rust values before use. `FFI` helpers that read tables document the layout they rely on.

## Output conventions

- Data goes to stdout; errors go to stderr as `prog: message`.
- Layouts copy the Linux tool (column order, labels, headers). Where Windows lacks a value, the
  column is `0`, `-` or `?` and the difference is recorded in `COMPATIBILITY.md`; a value is never
  invented.
- Colour is used only for `systemctl status` and only when stdout is a console and `NO_COLOR` is unset.

## apt: package backends

`cmd/apt.rs` drives winget and Scoop, never Debian packages.

- Specs carry their origin (`winget:Id`, `scoop:name`); a bare name must match one package.
- Commands that change packages print a plan and need `-y` or an interactive `y`.
- Backends can be replaced for tests: `DEBCLI_WINGET_EXE` and `DEBCLI_SCOOP_EXE` point at
  executables (`.cmd`/`.bat` run through `cmd.exe`). The QA suite uses mocks in `qa/mock`.
- Each backend's exit code is checked on its own (winget's "no applicable update" code counts as
  success; Scoop uses 0).

## Installed layout

```
%LOCALAPPDATA%\Programs\debcli\
  bin\debcli.exe            the executable
  bin\ip.exe, ss.exe, …     hard links to debcli.exe (copies if linking is not possible)
  share\debcli-compat.ps1   profile loader (installer copies it)
  share\commands.txt        command names installed (used for stale-entry cleanup)
  config\debcli.json        user config (created once; missing keys are added on reinstall)
  backup\                   timestamped copies of profiles and config before changes
```

The PowerShell profile gets one managed block (`# >>> debcli managed block >>>` …) that
dot-sources the loader. The block records whether a separator line break was added, so
removal restores the original bytes.

User PATH gets `bin` appended, so existing tools keep precedence.

## Portable layout

`package.ps1` creates `dist\debcli-<version>-portable.zip` with `debcli.exe`, `portable.ps1`,
`commands.txt`, the licence and notices. `portable.ps1` creates `bin\` with the hard links and
does not touch the profile, the registry or PATH unless `-AddToUserPath` is given.

## Build profile

Release: `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, and static C
runtime (`rs/.cargo/config.toml`). The result imports only Windows system DLLs.

## Testing layers

1. Unit tests (`cargo test`): pure functions such as formatting, prefix maths, parsers and the
   chmod mode grammar.
2. Clippy with warnings denied and `rustfmt --check`.
3. Automated QA (`qa/run-qa.ps1`): the installed binaries on the live system. See `QA.md`.
4. Release measurements (`qa/measure.ps1`).
