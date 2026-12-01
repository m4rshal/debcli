# QA

How debcli is verified, what each check covers, and what still needs a person. The current
results are recorded at the end of this file.

## Gates (run in this order)

```powershell
cd rs
cargo fmt --check                       # formatting
cargo clippy --all-targets -- -D warnings
cargo test                              # unit tests
cd ..
powershell -NoProfile -ExecutionPolicy RemoteSigned -File build.ps1       # release build + tests
powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1     # install
powershell -NoProfile -ExecutionPolicy RemoteSigned -File doctor.ps1      # environment
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1   # automated QA
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1 -IncludeNetworkApt
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\measure.ps1  # size, startup, imports
```

Uninstall / reinstall check:

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File uninstall.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File doctor.ps1
```

## Automated QA (`qa/run-qa.ps1`)

Every check prints `[PASS]` or `[FAIL]` and the exit code of the script is 1 when any check fails.

| Group | What it checks | Side effects |
|---|---|---|
| Meta | `--version`, command list, unknown command exit 2 | none |
| `--help` | every command accepts `--help` with exit 0 | none |
| P0 regression | Coreutils `ls` runs and lists; `df`; `sed`, `awk`, `less`, `wget`, `dig`, `curl` resolve and run; a fresh PowerShell resolves `ls`, `cat`, `pwd`, `wget`, `curl`, `ps`, `kill` to functions | none |
| P1 network | `ip` addr/`-br`/route/`-6`/neigh/link; `ip add` refused (exit 3); `ss -tulpn`, `-tan` (IPv6 correct), `-4 -ltn`; `ifconfig` and unknown interface (exit 1); `traceroute 127.0.0.1`; bad host (exit 1) | none (read-only) |
| P2 system | `uname -a`, `-r`, `-s`, `-m`, `-o`; `free -h` (human, not help), `free -m -t`; `lscpu`; `lsblk`, `lsblk -f` | none |
| P3 processes | `ps` layouts; `ps -o` with PowerShell-split lists; `pgrep -f` finds a marker-tagged test process; `pkill -f` ends only that process; `kill -0`, `kill -9` on a given PID; missing PID (exit 1); `-HUP` refused (exit 3); `top -b -n 1`; `top` without `-b` refused | **only** a process the script starts, tagged with a random marker |
| P4 services/logs | `systemctl` list-units, list-unit-files, status of a known service, is-active and is-enabled, missing unit (exit 4), `stop` of a missing unit (exit 4); `journalctl -n`, `-r -n`, `-p err`, `--since` refused (exit 3) | none (no real service is changed) |
| P5 apt (Windows packages) | usage (exit 2); install without `-y` refused in a non-terminal; unknown bare name (exit 1); remove unknown name; Debian-only command refused (exit 3); `list --installed` shows both origins; optional `search` against the live sources | none (confirmation refuses) |
| F10 apt upgrade (mock) | `--dry-run` lists winget and Scoop separately and changes nothing; `--backend winget` and `--backend scoop` limit the listing; unknown backend (exit 2); without `-y` refused, no upgrade call; duplicate app across origins reported; both up to date (exit 0); winget listing failure reported with scoop still listed (exit 1); scoop status failure (exit 1); `-y` runs the simulated upgrades (exit 0); a failing backend exit code is reported (exit 1); installing an already-installed package is skipped; the same app from the other origin warns | **mock backends only**; the real winget/Scoop are never asked to upgrade |
| P6 extended | `chmod u-w` and `chmod 644` set and clear the read-only attribute on a file with a Unicode name in a temp folder; `chmod +x` refused (exit 3); `chown`, `mount`, `umount`, `locate`, `htop` refused (exit 3) | temp folder, removed afterwards |

Mock backends (`qa/mock`):

- `winget.cmd` and `scoop.cmd` print fixed-width tables from `qa/mock/data`, selected by
  `MOCK_WINGET_MODE`, `MOCK_SCOOP_MODE` (`updates`/`outdated`, `none`/`clean`, `fail`) and the
  upgrade exit codes `MOCK_*_UPGRADE_EXIT`.
- `upgrade --all` and `update *` only append a line to `DEBCLI_MOCK_LOG`. The QA reads that log to
  prove that no real upgrade request happened where none was expected.

## Unit tests (`cargo test`)

Pure logic only: size formatting (free and lsblk styles), short-flag expansion, UTF-16 round
trip, IPv4 broadcast, IPv6/IPv4 scope, same-network prefix checks, neighbour state names,
winget and Scoop table parsing (including the boundary column), safe-token validation, the
Scoop status parser, the upgrade exit-code mapping, and the chmod mode grammar.

## Release measurements (`qa/measure.ps1`)

Reports binary size, average start-up time, the average time for `ip -br a`, the DLLs imported
from the PE import table, and the installed footprint (hard links counted once).

## Profile and shell compatibility

- Windows PowerShell 5.1: the QA suite runs under `powershell.exe` (verified).
- PowerShell 7: `pwsh` is not installed on the test machine. The installer handles it when present;
  this has not been run here (manual item).
- cmd.exe: `ip`, `ss`, `uname` etc. are plain executables, so they run from `cmd /c`. Verified
  with a cmd.exe run in the final checks.

## Manual QA (needs a person)

These need elevation, a second window, a real service or package, or a PowerShell 7 install.

1. Elevated shell: `systemctl stop`, `start`, `restart`, `enable`, `disable` on a service you own;
   confirm exit 4 when not elevated.
2. `kill` / `pkill` on a process owned by another user or a service: refused unelevated,
   succeeds elevated.
3. `apt install winget:<Id>`, `apt remove`, and `apt upgrade` on a disposable package. Answer `N`
   first to confirm nothing changes. (A real upgrade is not run by automation.)
4. `journalctl -f` in a second window while an event is generated.
5. `traceroute` to a host beyond the first hop.
6. `ps aux` and `top -b -n 1` elevated and unelevated (more command lines and owners readable).
7. PowerShell 7: profile loads the block; `ls`, `ps`, `kill` resolve as functions.
8. Fresh terminal: `ls -lah`, `ps -ef`, `kill`, `curl --version`, `apt list --installed`.

## Results: 0.1.0 release candidate

| Gate | Result |
|---|---|
| `cargo fmt --check` | pass |
| `cargo clippy --all-targets -- -D warnings` | pass (0 warnings) |
| `cargo test` | 14 passed, 0 failed |
| Release build (LTO, one codegen unit, stripped, static CRT) | pass; `debcli.exe` 2,234,880 bytes |
| Installed footprint | 22 hard links to one binary; 2.13 MiB on disk (copies would be about 49 MiB) |
| Start-up (`--version`, 50 runs) | 12.1 ms average, including process creation |
| `ip -br a` (50 runs) | 21.6 ms average |
| Imported DLLs | 9, all Windows system DLLs (static C runtime) |
| Install | pass; `debcli 0.1.0`; 22 command entries |
| Doctor | no failures |
| Automated QA, with network `apt search` | 94 passed, 0 failed |
| Automated QA, without network `apt search` (after uninstall / reinstall) | 93 passed, 0 failed |
| Uninstall / reinstall | pass: profile block, PATH entry and bin removed; reinstall restores all |
| Windows PowerShell 5.1 | QA suite runs under `powershell.exe` 5.1: pass |
| PowerShell 7 | not verified: `pwsh` is not installed on the test machine |
| cmd.exe | pass: `ip -br a`, `uname -r`, `free -m`, `ss -tln`, `apt --help`, `debcli --version` |
| Portable zip | pass: extracted to a clean folder, `portable.ps1` builds `bin\` (22 links), PATH unchanged, commands run |
| `apt upgrade` (mock backends) | 13 checks pass; the real winget and Scoop were never asked to upgrade |

The QA count differs between the two runs only because the network `apt search` check is
optional (`-IncludeNetworkApt`).

Known gaps: the elevated-only checks and PowerShell 7 remain manual (see above).
