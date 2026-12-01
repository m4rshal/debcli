# debcli

Linux-compatible CLI commands for native Windows (no WSL, no VM, no Linux kernel).
One Rust multicall binary (`debcli.exe`) provides `ip`, `ss`, `ps`, `systemctl`, `apt`, … via
per-command entries in `%LOCALAPPDATA%\Programs\debcli\bin`. Existing tools (Microsoft
Coreutils, Scoop `sed`/`gawk`/`less`/`wget`/`bind`, System32 `curl`) are kept as they are.

See **COMPATIBILITY.md** for every command, option, difference, and refusal.

## Layout

```
debcli\
  build.ps1            cargo build --release + cargo test
  install.ps1          installs bin entries, profile block, PATH, config (idempotent)
  update.ps1           reinstall + scoop update of the P0 packages
  uninstall.ps1       removes profile block, PATH entry and program files (keeps backup\)
  doctor.ps1           environment checks (exit 1 on FAIL)
  lib\common.ps1       profile block / PATH / encoding helpers (Windows PowerShell 5.1)
  share\debcli-compat.ps1   loaded from the profile; applies aliasOverrides only
  config\debcli.default.json
  rs\                  Rust crate (edition 2024), windows-sys 0.101, regex
  qa\run-qa.ps1        QA suite (78 checks)
  COMPATIBILITY.md
```

Installed to `%LOCALAPPDATA%\Programs\debcli\` (user scope, no administrator rights needed).

## Build, install, verify

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File build.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File doctor.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1            # add -IncludeNetworkApt for apt search
```

Open a new terminal after install (PATH and profile are read at startup).

Remove:

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File uninstall.ps1            # -RestoreBackup restores the last full profile backup
```

## Command entries

`debcli.exe` decides its command from its file name (`ip.exe` → `ip`), or from the first
argument when run as `debcli.exe ip …`. `install.ps1` copies `debcli.exe` once per command
listed by `debcli.exe list` and records them in `share\commands.txt`; commands removed from the
binary are deleted on the next install.

## Testing

- Unit tests: `cargo test` in `rs` (12 tests: formatting, network math, chmod modes,
  apt table parsing, ip neighbour states).
- QA (`qa\run-qa.ps1`): every command's `--help`, P0 regression, behavioural checks on the live
  system, process tests against a **self-started, marker-tagged** process only, file tests in a
  temporary directory with a Unicode name. Service start/stop and package installs are never
  executed by QA.

## Manual QA (needs a human or an elevated shell)

1. Elevated shell: `systemctl stop` / `start` / `restart` / `enable` / `disable` on a **test
   service you own**, and `systemctl status` afterwards. Confirm exit 4 when not elevated.
2. `kill` / `pkill` on a process owned by another user or by a service (expect "Operation not
   permitted" without elevation, success when elevated).
3. `apt install winget:<Id>` / `apt remove` / `apt upgrade` on a disposable package, answering
   the confirmation prompt (`N` first to confirm nothing changes).
4. `journalctl -f` in a second window while generating an event, and `journalctl --channel Application -n 20`.
5. `traceroute` to a host beyond the first hop (check hops and `*` lines).
6. `ps aux` and `top -b -n 1` while elevated (more processes readable: command lines, owners).
7. PowerShell 7: confirm `pwsh` profile loads the block (`doctor.ps1` shows the PS7 profile).
8. Open a fresh terminal and check `ls -lah`, `ps -ef`, `kill`, `curl --version`, `apt list --installed`.
