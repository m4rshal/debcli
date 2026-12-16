# debcli 0.1.0

[日本語](README.md) | **English**

Linux-compatible CLI commands for native Windows: no WSL, no VM, no Linux kernel.
One Rust multicall binary (`debcli.exe`) provides `ip`, `ss`, `ps`, `systemctl`, `apt`, … as
per-command entries. Existing tools (Microsoft Coreutils, Scoop `sed`/`gawk`/`less`/`wget`/`bind`,
the System32 `curl`) are kept as they are.

- **What each command does and where it differs from Linux:** `COMPATIBILITY.en.md`
- **How it is built:** `ARCHITECTURE.en.md`
- **How it is verified:** `QA.en.md`
- **Changes:** `CHANGELOG.en.md`
- **Licence:** `LICENSE` (MIT). Third-party notices: `THIRD_PARTY_NOTICES.en.md`

## Installation

After a GitHub Release is published, install the latest version from PowerShell 5.1+ with one command:

    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex

The Bootstrap downloads the Setup EXE and its SHA-256 sidecar, verifies the hash, and runs Setup in the current terminal. Setup persists under `%LOCALAPPDATA%\DebcliSetup` and installs debcli under `%LOCALAPPDATA%\Programs\debcli`. No administrator rights or separate PowerShell window are required.

`doctor.ps1` is a standalone environment diagnostic script in the repository, not a `debcli` subcommand. Run `./doctor.ps1` from the repository root. Use `debcli list` to view the installed CLI commands.

Pin a version or skip the confirmation prompt (progress remains visible):

    $env:DEBCLI_BOOTSTRAP_VERSION = '0.1.0'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_VERSION

    $env:DEBCLI_BOOTSTRAP_SILENT = '1'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_SILENT

**Distribution of debcli through WinGet is frozen due to technical issues.** `winget install --id m4rshal.Debcli` is not currently available. Use the GitHub Release Setup executable or Bootstrap for installation.

The WinGet backend used internally by the `apt` command is a separate feature and remains available. Setup does not automatically install, update, or uninstall Microsoft Coreutils or external Scoop dependencies.

## Two ways to use it

| | Installed (Setup / install.ps1) | Portable (dist\debcli-0.1.0-portable.zip) |
|---|---|---|
| Location | `%LOCALAPPDATA%\Programs\debcli\` | any folder you choose |
| PowerShell profile | one managed block, reversible | not touched |
| PATH | `bin` appended to the user PATH | not touched (optional `-AddToUserPath`) |
| Aliases | `ls`, `cat`, `pwd`, `wget`, `curl`, `ps`, `kill` replaced in new shells | none |
| Uninstall | Windows Settings / Setup CLI / uninstall.ps1 | delete the folder |

Both use the same `debcli.exe`. Neither needs administrator rights.

## Repository layout

```
debcli\
  build.ps1            release build + unit tests
  install.ps1          installs entries, profile block, PATH, config (idempotent)
  update.ps1           rebuild, reinstall, update P0 Scoop packages
  uninstall.ps1        removes profile block, PATH entry and program files (keeps backup\)
  doctor.ps1           environment checks (exit 1 on FAIL)
  package.ps1          portable ZIP + Setup EXE + SHA-256 under dist\ (ignored by git)
  build-setup.ps1      builds and tests the Rust Setup EXE
  installer/main.rs    Setup CLI, persistence and uninstall registration
  winget/generate.ps1  frozen; experimental WinGet distribution manifest generator
  portable.ps1         portable setup (hard links in bin\, no system changes)
  lib\common.ps1       profile block / PATH / encoding helpers (Windows PowerShell 5.1)
  share\debcli-compat.ps1   profile loader; applies aliasOverrides only
  config\debcli.default.json
  rs\                  Rust crate (edition 2024): windows-sys 0.101, regex
  qa\run-qa.ps1        automated QA suite
  qa\measure.ps1       size, start-up time, imported DLLs, installed footprint
  qa\mock\             mock winget/scoop for apt QA
  LICENSE, CHANGELOG.md, THIRD_PARTY_NOTICES.md, ARCHITECTURE.md, COMPATIBILITY.md, QA.md
```

## Build, install, verify

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File build.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File doctor.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1            # -IncludeNetworkApt adds apt search
```

Open a new terminal after installing: PATH and the profile are read at start-up.

Portable:

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File package.ps1               # writes dist\debcli-0.1.0-portable.zip
# unzip it, then in that folder:
powershell -NoProfile -ExecutionPolicy RemoteSigned -File portable.ps1
```

Remove the installed copy:

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File uninstall.ps1            # -RestoreBackup restores the last full profile backup
```

## Command entries

`debcli.exe` picks its command from its file name (`ip.exe` → `ip`), or from the first argument
when run as `debcli.exe ip …`. The installer creates one hard link per command listed by
`debcli.exe list` and records them in `share\commands.txt`. Entries for commands that no longer
exist are removed on the next install.

## Using apt

`apt` manages Windows packages through winget and Scoop; it never installs Debian packages.

```text
apt search git                              # shows winget:<Id> and scoop:<name>
apt install winget:Git.Git                  # plan, then confirmation
apt upgrade --dry-run                       # what each backend would upgrade, nothing changed
apt upgrade --backend scoop                 # only Scoop (also: winget, all)
apt remove scoop:git -y
```

## Tests

- Unit tests: `cargo test` in `rs` (16 tests).
- Lint: `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` in `rs`.
- QA: `qa\run-qa.ps1` (110 checks, 111 with the optional network `apt search`; see `QA.en.md`). Process tests use only a process the script
  starts itself. `apt upgrade` is tested against mock backends, so no real update runs.

## Manual QA

Listed in `QA.en.md`: elevated service control, process ownership, real package changes, live
journal, remote traceroute, PowerShell 7, and a fresh-terminal check.
