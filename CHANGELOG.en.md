# Changelog

[日本語](CHANGELOG.md) | **English**

All notable changes to debcli are recorded here. Versions follow semantic versioning from 0.1.0.

## Unreleased (follow-up to the 0.1.0 release candidate)

Not tagged or published. The version stays 0.1.0 (release candidate).

### Fixed
- **F01 `ss`**: column widths are computed from the content. Long IPv6 addresses and process names
  no longer run into the next column, and redirected output keeps the separation. IPv6 scope IDs are
  shown as `[addr%index]:port`.
- **F02 `ip`**: `ip r`, `ip route` and `ip -4 r` show IPv4 routes; `ip -6 r` shows IPv6. `ip a` shows
  both families, `-4`/`-6` filter as before.
- **F03 `ip`**: the metric printed for a route is the effective metric (route metric + interface
  metric when automatic metric is enabled). Verified against `Get-NetRoute` for IPv4 and IPv6. `scope`
  and `src` are no longer printed, because Windows does not report them and they were estimates.
  `proto` is the Windows protocol number, not a translated name.
- **F06 `ip -br`**: columns are sized from the data, including names with spaces and wide characters.
- **F07 `ss`**: Recv-Q and Send-Q print `-` (not a measured 0).
- **F08 `free`, `top`**: free and shared are `-` (not available); buff/cache is the system cache;
  swap is the measured page-file usage. The earlier commit-charge estimate of swap is removed.
  `free -w` adds the commit charge and each page file.
- **F04/F05 `lsblk`**: a tree of physical disks and partitions (`PhysicalDriveN`, `PartitionN`) with
  volumes. Partition tables need administrator rights; without them the disk says so. Volumes that are
  not on a physical disk are listed at the top level as `vfs`, `net`, `removable`, `rom`, `ram`, or
  `other`, and never get an invented disk or partition number. `-p` shows partition types.
- **F09 `du`**: documented (Microsoft Coreutils tool, not reimplemented). Junction loops do not hang it;
  runtime grows with the number of files. Regression test added.

### Added
- `free -w`, `lsblk -p`, `lsblk -n` (tree and `-f`, `-b` kept compatible).
- Regression QA for F01–F09 in `qa/run-qa.ps1`.

## 0.1.0 - initial release candidate

### Added
- Rust multicall binary `debcli.exe` with argv[0] dispatch (`ip.exe` → `ip`) and `debcli <cmd>`.
- `ip` (addr, link, route, neigh; `-4`, `-6`, `-br`, `dev`) from the IP Helper API.
- `ss` (TCP/UDP with owning process; `-t -u -l -a -n -p -4 -6 -H`).
- `ifconfig`, `traceroute` (IPv4 ICMP, TTL probing).
- `uname`, `free`, `lscpu`, `lsblk` (Windows NT version, memory, CPU topology, volumes).
- `ps` (default, `aux`, `-ef`, `-p`, `-C`, `-o`), `pgrep`, `pkill`, `kill` (TERM/KILL/0), `top -b`.
- `systemctl` over the Service Control Manager (list, status, is-active, is-enabled, start/stop/restart,
  enable/disable; administrator rights needed for changes).
- `journalctl` over the Windows Event Log (`-n -r -f -u -p --channel`).
- `apt` as a wrapper over winget and Scoop: search, show, list, install, remove, update, and upgrade.
  `upgrade` lists each backend's updates separately, supports `--backend winget|scoop|all` and
  `--dry-run`, checks each backend's exit code, and flags duplicate installations.
  `install` skips packages already installed from the same origin and warns about the other origin.
- `chmod` (read-only attribute only). `chown`, `mount`, `umount`, `locate`, `htop` refuse with exit 3.
- PowerShell 5.1 and 7 profile integration through one managed block; alias overrides are config-driven.
- Installer (`install.ps1`), uninstaller (`uninstall.ps1`), updater (`update.ps1`), doctor
  (`doctor.ps1`), build script (`build.ps1`), portable setup (`portable.ps1`), packager
  (`package.ps1`), release measurements (`qa/measure.ps1`).
- Automated QA suite (`qa/run-qa.ps1`) with mock backends for `apt`, and unit tests.

### Packaging
- Installed command entries are hard links to one `debcli.exe` (falls back to copies).
- The C runtime is linked statically; the binary imports only Windows system DLLs.
- Release profile: LTO, one codegen unit, stripped symbols.

### Known limitations
- No interactive `top`/`htop`; `journalctl --since` and boot-scoped views are not provided.
- Windows has no catchable signals: `kill`/`pkill` TERM and KILL both force termination.
- Several outputs approximate Linux values; see `COMPATIBILITY.md`.
