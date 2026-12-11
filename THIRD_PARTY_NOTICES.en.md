# Third-party notices

[日本語](THIRD_PARTY_NOTICES.md) | **English**

## Rust crates compiled into `debcli.exe`

Versions are those in `rs/Cargo.lock`. Each crate is distributed under the license shown; the
full license texts are in the crate sources and are reproduced below by name.

| Crate | Version | License | Use |
|---|---|---|---|
| regex | 1.13.2 | MIT OR Apache-2.0 | pattern matching (pgrep, pkill) |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | regex engine (transitive) |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 | regex parser (transitive) |
| aho-corasick | 1.1.5 | Unlicense OR MIT | string search (transitive) |
| memchr | 2.8.3 | Unlicense OR MIT | byte search (transitive) |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 | Win32 API bindings |
| windows-link | 0.101.0 | MIT OR Apache-2.0 | link helper for windows-sys |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | terminal display width for table columns |

Where a crate offers a choice of licenses, debcli uses it under the license shown above. The
MIT license texts are in each crate's `LICENSE-MIT` (or `license-mit`) file; the Apache-2.0 texts
are in `LICENSE-APACHE` (or `license-apache-2.0`); the Unlicense text is in `COPYING` for
aho-corasick and memchr.

## Tools used at run time but not included in the package

These are installed separately (through Scoop, WinGet or Windows itself) and are **not**
redistributed with debcli. Their licenses apply to those installed copies:

- Microsoft Coreutils (`ls`, `grep`, `df`, … in `C:\Program Files\coreutils\bin`).
- Scoop packages `sed` and `gawk` (GNU, GPL), `wget` (GNU, GPL), `less`, `bind` (BIND, MPL-2.0),
  `cacert` (Mozilla CA bundle, MPL-2.0).
- `curl.exe` shipped with Windows.
- winget and Scoop themselves, used by `apt`.

Check the upstream projects for the authoritative license terms of these tools.

## Windows system libraries

The binary imports Windows system DLLs only (kernel32, advapi32, iphlpapi, ws2_32, psapi,
wevtapi, ntdll, bcryptprimitives, api-ms-win-core-*). They are part of Windows and are not
redistributed.

The C runtime is linked statically (`rs/.cargo/config.toml`), so no Visual C++ runtime DLL is
required.
