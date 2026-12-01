//! apt: a wrapper that manages WINDOWS packages through winget and Scoop.
//! It does not install Debian packages or Linux binaries. Package specs carry their origin:
//!   winget:Git.Git    scoop:git
//! A bare name is accepted only when it matches exactly one package across both origins;
//! otherwise the command stops and lists the candidates. Install, remove and upgrade print
//! the plan and require confirmation (-y, or answer 'y' at the prompt).

use crate::util;
use std::io::{self, BufRead, IsTerminal, Write};
use std::process::{Command, Stdio};

const HELP: &str = "\
Usage: apt [-y] COMMAND [PACKAGE...]
NOTE: this apt manages Windows packages (winget and Scoop), not Debian packages.
Commands:
  update                  refresh winget sources and Scoop buckets
  search TERM...          search both origins
  show ORIGIN:ID          show details (winget:ID or scoop:NAME)
  list [--installed]      list installed packages from both origins
  install PKG...          install (plan + confirmation)
  remove|purge PKG...     uninstall (plan + confirmation)
  upgrade [--backend winget|scoop|all] [--dry-run]
                          list what each backend would upgrade, confirm, then upgrade
                          (--dry-run lists only and changes nothing)
Package spec: winget:<Id> or scoop:<name>. A bare name must match exactly one package.
Options: -y  assume yes";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Origin {
    Winget,
    Scoop,
}

impl Origin {
    fn label(self) -> &'static str {
        match self {
            Origin::Winget => "winget",
            Origin::Scoop => "scoop",
        }
    }
}

#[derive(Clone, Debug)]
struct Pkg {
    origin: Origin,
    /// winget Id, or Scoop app name (bucket prefix kept when given)
    key: String,
    name: String,
    version: String,
}

impl Pkg {
    fn spec(&self) -> String {
        format!("{}:{}", self.origin.label(), self.key)
    }
}

fn safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
}

/// winget's "no applicable update" result (0x8A15002B), i.e. nothing to upgrade.
const WINGET_NO_UPDATE: i32 = -1_978_335_189;

/// Executable for winget. `DEBCLI_WINGET_EXE` overrides it (used by QA with mock backends).
fn winget_exe() -> std::ffi::OsString {
    std::env::var_os("DEBCLI_WINGET_EXE").unwrap_or_else(|| "winget.exe".into())
}

/// Builds a command for a direct executable; .cmd/.bat files run through cmd.exe.
fn direct_command(exe: &std::ffi::OsStr, args: &[&str]) -> Command {
    let is_script = std::path::Path::new(exe)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        .unwrap_or(false);
    let mut cmd = if is_script {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(exe);
        c
    } else {
        Command::new(exe)
    };
    cmd.args(args);
    cmd
}

/// Runs a prepared command. Returns (exit code, captured stdout). With `inherit`, output goes
/// straight to the console and the captured string is empty.
fn run_command(mut cmd: Command, inherit: bool, name: &str) -> Result<(i32, String), String> {
    cmd.stdin(Stdio::null());
    if inherit {
        cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
        return match cmd.status() {
            Ok(s) => Ok((s.code().unwrap_or(1), String::new())),
            Err(e) => Err(format!("{} is not available: {}", name, e)),
        };
    }
    cmd.stderr(Stdio::null());
    match cmd.output() {
        Ok(o) => Ok((
            o.status.code().unwrap_or(1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )),
        Err(e) => Err(format!("{} is not available: {}", name, e)),
    }
}

/// Runs winget directly. Returns (exit code, stdout).
fn winget(args: &[&str], inherit: bool) -> Result<(i32, String), String> {
    run_command(direct_command(&winget_exe(), args), inherit, "winget")
}

/// Runs Scoop. Default: through PowerShell (scoop is a PowerShell script). With
/// `DEBCLI_SCOOP_EXE` set, that executable is run instead (QA mocks). Args must be safe tokens.
fn scoop(args: &[&str], inherit: bool) -> Result<(i32, String), String> {
    for a in args {
        if !safe_token(a) && !a.starts_with('-') && *a != "*" {
            return Err(format!("refusing unsafe argument for scoop: {}", a));
        }
    }
    let cmd = match std::env::var_os("DEBCLI_SCOOP_EXE") {
        Some(exe) => direct_command(&exe, args),
        None => {
            let line = format!("& scoop {}", args.join(" "));
            let mut c = Command::new("powershell.exe");
            c.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &line,
            ]);
            c
        }
    };
    run_command(cmd, inherit, "scoop")
}

/// Parses a fixed-width table whose header line starts with `first` and contains `cols`.
/// Returns one Vec<String> (cells in `cols` order) per data row.
fn parse_table(text: &str, first: &str, cols: &[&str]) -> Vec<Vec<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let hdr_idx = match lines
        .iter()
        .position(|l| l.starts_with(first) && cols.iter().all(|c| l.contains(c)))
    {
        Some(i) => i,
        None => return Vec::new(),
    };
    let hdr: Vec<char> = lines[hdr_idx].chars().collect();
    let starts: Vec<usize> = cols
        .iter()
        .map(|c| {
            let s: String = hdr.iter().collect();
            s.find(c).map(|b| s[..b].chars().count()).unwrap_or(0)
        })
        .collect();
    let mut rows = Vec::new();
    for line in lines.iter().skip(hdr_idx + 1) {
        if line.trim().is_empty() || line.chars().all(|c| c == '-') {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut cells = Vec::new();
        for (i, &s) in starts.iter().enumerate() {
            let e = starts.get(i + 1).copied().unwrap_or(chars.len());
            let seg: String = chars
                .get(s.min(chars.len())..e.min(chars.len()))
                .unwrap_or(&[])
                .iter()
                .collect();
            cells.push(seg.trim().to_string());
        }
        if cells.first().is_some_and(|c| !c.is_empty()) {
            rows.push(cells);
        }
    }
    rows
}

fn winget_search(term: &str) -> Vec<Pkg> {
    match winget(
        &[
            "search",
            "--query",
            term,
            "--source",
            "winget",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        false,
    ) {
        Ok((_, out)) => parse_table(&out, "Name", &["Name", "Id", "Version", "Match"])
            .into_iter()
            .map(|c| Pkg {
                origin: Origin::Winget,
                name: c[0].clone(),
                key: c[1].clone(),
                version: c[2].clone(),
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn scoop_search(term: &str) -> Vec<Pkg> {
    match scoop(&["search", term], false) {
        Ok((_, out)) => parse_table(&out, "Name", &["Name", "Version", "Source", "Binaries"])
            .into_iter()
            .map(|c| Pkg {
                origin: Origin::Scoop,
                name: c[0].clone(),
                key: format!("{}/{}", c[2], c[0]),
                version: c[1].clone(),
            })
            .map(|mut p| {
                // scoop search prints "bucket" in Source; the install key is the bare name when the
                // bucket is main (the default), otherwise bucket/name.
                if p.key.starts_with("main/") {
                    p.key = p.name.clone();
                }
                p
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn installed() -> Vec<Pkg> {
    let mut v = Vec::new();
    if let Ok((_, out)) = winget(
        &[
            "list",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        false,
    ) {
        for c in parse_table(&out, "Name", &["Name", "Id", "Version", "Available"]) {
            if c[1].starts_with("MSIX\\") {
                continue; // Store/MSIX packages are not manageable through winget uninstall
            }
            v.push(Pkg {
                origin: Origin::Winget,
                name: c[0].clone(),
                key: c[1].clone(),
                version: c[2].clone(),
            });
        }
    }
    if let Ok((_, out)) = scoop(&["list"], false) {
        for c in parse_table(&out, "Name", &["Name", "Version", "Source", "Updated"]) {
            v.push(Pkg {
                origin: Origin::Scoop,
                name: c[0].clone(),
                key: c[0].clone(),
                version: c[1].clone(),
            });
        }
    }
    v
}

fn confirm(prompt: &str, assume_yes: bool) -> bool {
    if assume_yes {
        return true;
    }
    if !io::stdin().is_terminal() {
        eprintln!("apt: confirmation needed; re-run with -y");
        return false;
    }
    print!("{} [y/N] ", prompt);
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Resolves a user spec to one package. Explicit origins are trusted; bare names must be unique.
fn resolve(spec: &str, from_installed: bool) -> Result<Pkg, String> {
    if let Some(id) = spec.strip_prefix("winget:") {
        return Ok(Pkg {
            origin: Origin::Winget,
            name: id.to_string(),
            key: id.to_string(),
            version: String::new(),
        });
    }
    if let Some(name) = spec.strip_prefix("scoop:") {
        return Ok(Pkg {
            origin: Origin::Scoop,
            name: name.to_string(),
            key: name.to_string(),
            version: String::new(),
        });
    }
    let pool: Vec<Pkg> = if from_installed {
        installed()
    } else {
        let mut v = winget_search(spec);
        v.extend(scoop_search(spec));
        v
    };
    let want = spec.to_ascii_lowercase();
    let hits: Vec<Pkg> = pool
        .into_iter()
        .filter(|p| {
            p.name.eq_ignore_ascii_case(spec)
                || p.key.eq_ignore_ascii_case(spec)
                || p.key.to_ascii_lowercase().ends_with(&format!(".{}", want))
        })
        .collect();
    match hits.len() {
        0 => Err(format!("Unable to locate package {}", spec)),
        1 => Ok(hits[0].clone()),
        _ => {
            let mut msg = format!("'{}' is ambiguous. Use an explicit origin:", spec);
            for h in &hits {
                msg += &format!("\n    {}  {}", h.spec(), h.name);
            }
            Err(msg)
        }
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) || args.is_empty() {
        println!("{}", HELP);
        return if args.is_empty() {
            util::USAGE
        } else {
            util::OK
        };
    }
    let assume_yes = args.iter().any(|a| a == "-y" || a == "--yes");
    let rest: Vec<&str> = args
        .iter()
        .filter(|a| *a != "-y" && *a != "--yes" && *a != "-q")
        .map(String::as_str)
        .collect();
    let cmd = match rest.first() {
        Some(c) => *c,
        None => return util::usage_err(prog, "no command given"),
    };
    let pkgs = &rest[1..];
    match cmd {
        "update" => update(),
        "search" => search(pkgs),
        "show" => show(prog, pkgs),
        "list" => list(),
        "install" => install(prog, pkgs, assume_yes),
        "remove" | "purge" => remove(prog, pkgs, assume_yes),
        "upgrade" | "full-upgrade" => upgrade(prog, pkgs, assume_yes),
        "download" | "build-dep" | "source" => {
            util::unsupported(prog, cmd, "Debian packages do not exist on Windows")
        }
        other => util::usage_err(prog, format!("unknown command '{}'", other)),
    }
}

fn update() -> i32 {
    let mut code = util::OK;
    println!("apt: refreshing winget sources");
    match winget(&["source", "update", "--accept-source-agreements"], true) {
        Ok((0, _)) => {}
        Ok((c, _)) => code = c,
        Err(e) => return util::err_ret("apt", e, util::FAIL),
    }
    println!("apt: updating Scoop and buckets");
    match scoop(&["update"], true) {
        Ok((0, _)) => {}
        Ok((c, _)) => code = c,
        Err(e) => return util::err_ret("apt", e, util::FAIL),
    }
    code
}

fn search(terms: &[&str]) -> i32 {
    if terms.is_empty() {
        return util::usage_err("apt", "search needs a term");
    }
    let mut found = 0;
    for t in terms {
        for p in winget_search(t).into_iter().chain(scoop_search(t)) {
            println!("{} {}\n    {}", p.spec(), p.version, p.name);
            found += 1;
        }
    }
    if found == 0 { util::FAIL } else { util::OK }
}

fn show(prog: &str, specs: &[&str]) -> i32 {
    let spec = match specs.first() {
        Some(s) => *s,
        None => return util::usage_err(prog, "show needs a package spec"),
    };
    let p = match resolve(spec, false) {
        Ok(p) => p,
        Err(e) => return util::err_ret(prog, e, util::FAIL),
    };
    match p.origin {
        Origin::Winget => match winget(
            &[
                "show",
                "--id",
                &p.key,
                "--exact",
                "--accept-source-agreements",
            ],
            true,
        ) {
            Ok((c, _)) => c,
            Err(e) => util::err_ret(prog, e, util::FAIL),
        },
        Origin::Scoop => match scoop(&["info", &p.key], true) {
            Ok((c, _)) => c,
            Err(e) => util::err_ret(prog, e, util::FAIL),
        },
    }
}

fn list() -> i32 {
    println!("Listing... (installed packages)");
    for p in installed() {
        println!("{}/{} {}", p.key, p.origin.label(), p.version);
    }
    util::OK
}

fn install(prog: &str, specs: &[&str], assume_yes: bool) -> i32 {
    if specs.is_empty() {
        return util::usage_err(prog, "install needs a package");
    }
    let mut plan: Vec<Pkg> = Vec::new();
    for s in specs {
        match resolve(s, false) {
            Ok(p) => plan.push(p),
            Err(e) => return util::err_ret(prog, e, util::FAIL),
        }
    }
    // Duplicate handling: skip what this origin already has; warn about the other origin.
    let have = installed();
    let mut todo: Vec<Pkg> = Vec::new();
    for p in plan {
        if have
            .iter()
            .any(|i| i.origin == p.origin && i.key.eq_ignore_ascii_case(&p.key))
        {
            println!("apt: {} is already installed; skipping", p.spec());
            continue;
        }
        if have
            .iter()
            .any(|i| i.origin != p.origin && i.name.eq_ignore_ascii_case(&p.name))
        {
            println!(
                "apt: warning: {} is already installed from the other origin; this creates a duplicate",
                p.spec()
            );
        }
        todo.push(p);
    }
    if todo.is_empty() {
        println!("apt: nothing to install");
        return util::OK;
    }
    let plan = todo;
    println!("The following packages will be installed (Windows packages, origin shown):");
    for p in &plan {
        println!(
            "  {}  {}",
            p.spec(),
            if p.version.is_empty() {
                String::new()
            } else {
                p.version.clone()
            }
        );
    }
    if !confirm("Do you want to continue?", assume_yes) {
        return util::err_ret(prog, "aborted", util::FAIL);
    }
    let mut code = util::OK;
    for p in &plan {
        let r = match p.origin {
            Origin::Winget => winget(
                &[
                    "install",
                    "--id",
                    &p.key,
                    "--exact",
                    "--source",
                    "winget",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                ],
                true,
            ),
            Origin::Scoop => scoop(&["install", &p.key], true),
        };
        match r {
            Ok((0, _)) => {}
            Ok((c, _)) => {
                eprintln!("apt: install of {} failed (exit {})", p.spec(), c);
                code = util::FAIL;
            }
            Err(e) => {
                eprintln!("apt: {}", e);
                code = util::FAIL;
            }
        }
    }
    code
}

fn remove(prog: &str, specs: &[&str], assume_yes: bool) -> i32 {
    if specs.is_empty() {
        return util::usage_err(prog, "remove needs a package");
    }
    let mut plan: Vec<Pkg> = Vec::new();
    for s in specs {
        match resolve(s, true) {
            Ok(p) => plan.push(p),
            Err(e) => return util::err_ret(prog, e, util::FAIL),
        }
    }
    println!("The following packages will be REMOVED:");
    for p in &plan {
        println!("  {}", p.spec());
    }
    if !confirm("Do you want to continue?", assume_yes) {
        return util::err_ret(prog, "aborted", util::FAIL);
    }
    let mut code = util::OK;
    for p in &plan {
        let r = match p.origin {
            Origin::Winget => winget(
                &[
                    "uninstall",
                    "--id",
                    &p.key,
                    "--exact",
                    "--disable-interactivity",
                ],
                true,
            ),
            Origin::Scoop => scoop(&["uninstall", &p.key], true),
        };
        match r {
            Ok((0, _)) => {}
            Ok((c, _)) => {
                eprintln!("apt: remove of {} failed (exit {})", p.spec(), c);
                code = util::FAIL;
            }
            Err(e) => {
                eprintln!("apt: {}", e);
                code = util::FAIL;
            }
        }
    }
    code
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Backend {
    Winget,
    Scoop,
}

impl Backend {
    fn label(self) -> &'static str {
        match self {
            Backend::Winget => "winget",
            Backend::Scoop => "scoop",
        }
    }
}

/// One package that a backend reports as upgradable.
#[derive(Clone, Debug)]
struct Upgrade {
    backend: Backend,
    /// winget Id or Scoop app name
    key: String,
    name: String,
    from: String,
    to: String,
}

/// Result of asking one backend what it would upgrade.
enum Listing {
    Ok(Vec<Upgrade>),
    Failed(String),
}

fn list_winget_upgrades() -> Listing {
    match winget(
        &[
            "upgrade",
            "--source",
            "winget",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        false,
    ) {
        Err(e) => Listing::Failed(e),
        Ok((code, out)) if code == 0 || code == WINGET_NO_UPDATE => Listing::Ok(
            parse_table(
                &out,
                "Name",
                &["Name", "Id", "Version", "Available", "Source"],
            )
            .into_iter()
            .map(|c| Upgrade {
                backend: Backend::Winget,
                key: c[1].clone(),
                name: c[0].clone(),
                from: c[2].clone(),
                to: c[3].clone(),
            })
            .collect(),
        ),
        Ok((code, _)) => Listing::Failed(format!("winget upgrade listing failed (exit {})", code)),
    }
}

fn list_scoop_upgrades() -> Listing {
    match scoop(&["status"], false) {
        Err(e) => Listing::Failed(e),
        Ok((0, out)) => Listing::Ok(
            parse_table(
                &out,
                "Name",
                &["Name", "Installed Version", "Latest Version"],
            )
            .into_iter()
            .map(|c| Upgrade {
                backend: Backend::Scoop,
                key: c[0].clone(),
                name: c[0].clone(),
                from: c[1].clone(),
                to: c[2].clone(),
            })
            .collect(),
        ),
        Ok((code, _)) => Listing::Failed(format!("scoop status failed (exit {})", code)),
    }
}

/// Maps a backend's upgrade exit code to success or failure.
fn upgrade_succeeded(backend: Backend, code: i32) -> bool {
    match backend {
        Backend::Winget => code == 0 || code == WINGET_NO_UPDATE,
        Backend::Scoop => code == 0,
    }
}

fn upgrade(prog: &str, args: &[&str], assume_yes: bool) -> i32 {
    let mut only: Option<Backend> = None;
    let mut dry_run = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--backend" => match it.next().copied() {
                Some("winget") => only = Some(Backend::Winget),
                Some("scoop") => only = Some(Backend::Scoop),
                Some("all") => only = None,
                Some(other) => {
                    return util::usage_err(
                        prog,
                        format!("unknown backend '{}' (winget, scoop, all)", other),
                    );
                }
                None => return util::usage_err(prog, "--backend needs winget, scoop or all"),
            },
            "--dry-run" => dry_run = true,
            other => return util::usage_err(prog, format!("unexpected argument '{}'", other)),
        }
    }
    let selected = |b: Backend| only.is_none() || only == Some(b);

    // 1. Ask each selected backend what it would change.
    let mut errors = 0;
    let mut plan: Vec<Upgrade> = Vec::new();
    for b in [Backend::Winget, Backend::Scoop] {
        if !selected(b) {
            continue;
        }
        let listing = match b {
            Backend::Winget => list_winget_upgrades(),
            Backend::Scoop => list_scoop_upgrades(),
        };
        match listing {
            Listing::Ok(list) => {
                println!("{}: {} package(s) can be upgraded", b.label(), list.len());
                for u in &list {
                    println!(
                        "  {}:{}  {} -> {}  ({})",
                        b.label(),
                        u.key,
                        u.from,
                        u.to,
                        u.name
                    );
                }
                plan.extend(list);
            }
            Listing::Failed(msg) => {
                eprintln!("apt: {}: {}", b.label(), msg);
                errors += 1;
            }
        }
    }

    // 2. The same app upgradable from both origins means it is installed twice. Report it.
    for (i, a) in plan.iter().enumerate() {
        for b in plan.iter().skip(i + 1) {
            if a.backend != b.backend && a.name.eq_ignore_ascii_case(&b.name) {
                println!(
                    "note: '{}' is installed from both winget and scoop (duplicate installation); both are listed",
                    a.name
                );
            }
        }
    }

    if plan.is_empty() {
        if errors > 0 {
            return util::FAIL;
        }
        println!("apt: all selected backends are up to date");
        return util::OK;
    }
    if dry_run {
        println!("apt: dry run, nothing changed");
        return if errors > 0 { util::FAIL } else { util::OK };
    }

    println!("The listed packages will be upgraded by their own backend.");
    if !confirm("Do you want to continue?", assume_yes) {
        return util::err_ret("apt", "aborted", util::FAIL);
    }

    // 3. Run each backend that has work, and check its own exit code.
    let mut failed = errors > 0;
    for b in [Backend::Winget, Backend::Scoop] {
        if !plan.iter().any(|u| u.backend == b) {
            continue;
        }
        let r = match b {
            Backend::Winget => winget(
                &[
                    "upgrade",
                    "--all",
                    "--source",
                    "winget",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                    "--disable-interactivity",
                ],
                true,
            ),
            Backend::Scoop => scoop(&["update", "*"], true),
        };
        match r {
            Ok((code, _)) if upgrade_succeeded(b, code) => {
                println!("apt: {} upgrade finished", b.label());
            }
            Ok((code, _)) => {
                eprintln!("apt: {} upgrade failed (exit {})", b.label(), code);
                failed = true;
            }
            Err(e) => {
                eprintln!("apt: {}", e);
                failed = true;
            }
        }
    }
    if failed { util::FAIL } else { util::OK }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_winget_search_table() {
        let hdr = format!("{:<22}{:<16}{:<12}{}", "Name", "Id", "Version", "Match");
        let sep = "-".repeat(60);
        let r1 = format!("{:<22}{:<16}{:<12}", "Git", "Git.Git", "2.56.1");
        let r2 = format!(
            "{:<22}{:<16}{:<12}{}",
            "OpenCherry Desktop", "4nrry.OpenCherry", "0.0.1", "Tag: git"
        );
        let text = format!(
            "{}
{}
{}
{}
",
            hdr, sep, r1, r2
        );
        let rows = parse_table(&text, "Name", &["Name", "Id", "Version", "Match"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], vec!["Git", "Git.Git", "2.56.1", ""]);
        assert_eq!(rows[1][0], "OpenCherry Desktop");
        assert_eq!(rows[1][2], "0.0.1");
    }

    #[test]
    fn parses_scoop_list_table() {
        let hdr = format!(
            "{:<15}{:<12}{:<7}{:<20}{}",
            "Name", "Version", "Source", "Updated", "Info"
        );
        let sep = "-".repeat(60);
        let r1 = format!(
            "{:<15}{:<12}{:<7}{:<20}",
            "git", "2.47.1.2", "main", "2026-12-01 12:17:41"
        );
        let text = format!(
            "Installed apps:

{}
{}
{}
",
            hdr, sep, r1
        );
        let rows = parse_table(&text, "Name", &["Name", "Version", "Source", "Updated"]);
        assert_eq!(
            rows,
            vec![vec!["git", "2.47.1.2", "main", "2026-12-01 12:17:41"]]
        );
    }

    #[test]
    fn parses_scoop_status_table() {
        let hdr = format!(
            "{:<12}{:<19}{:<16}{}",
            "Name", "Installed Version", "Latest Version", "Info"
        );
        let r1 = format!("{:<12}{:<19}{:<16}", "git", "2.47.1.2", "2.48.0");
        let text = format!("Scoop out of date.\n\n{}\n{}\n", hdr, r1);
        let rows = parse_table(
            &text,
            "Name",
            &["Name", "Installed Version", "Latest Version"],
        );
        assert_eq!(rows, vec![vec!["git", "2.47.1.2", "2.48.0"]]);
    }

    #[test]
    fn exit_codes_are_mapped_per_backend() {
        assert!(upgrade_succeeded(Backend::Winget, 0));
        assert!(upgrade_succeeded(Backend::Winget, WINGET_NO_UPDATE));
        assert!(!upgrade_succeeded(Backend::Winget, 1));
        assert!(upgrade_succeeded(Backend::Scoop, 0));
        assert!(!upgrade_succeeded(Backend::Scoop, WINGET_NO_UPDATE));
        assert!(!upgrade_succeeded(Backend::Scoop, 1));
    }

    #[test]
    fn safe_tokens_reject_shell_metacharacters() {
        assert!(safe_token("git"));
        assert!(safe_token("main/git"));
        assert!(!safe_token("git; rm -rf"));
        assert!(!safe_token("a&b"));
    }
}
