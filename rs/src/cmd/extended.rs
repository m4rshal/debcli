//! Phase 7 commands: evaluated for Windows semantics.
//! chmod: only the read-only attribute maps cleanly (u+w, u-w, or an octal mode owner write
//! bit). Read, execute, group and other bits have no NTFS equivalent and are refused.
//! chown, mount, umount, locate and htop: no faithful Windows equivalent; refused with a hint.

use crate::util;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_READONLY, GetFileAttributesW, SetFileAttributesW,
};

const INVALID_ATTR: u32 = u32::MAX;

const CHMOD_HELP: &str = "\
Usage: chmod [-R] [-v] MODE FILE...
  MODE: u+w / u-w / +w / -w (sets or clears the read-only attribute), or an octal mode
        whose owner-write bit decides it (644 -> owner 6 has write, so writable).
  Read, execute, group and other bits are not supported: NTFS uses ACLs (see icacls).
  Group/other-only write changes (g+w, o-w) have no Windows meaning and are no-ops.";

#[derive(Debug, PartialEq)]
enum Mode {
    /// Make the file writable (true) or read-only (false).
    Set(bool),
    /// Valid Linux mode with no Windows effect (group/other write).
    Noop,
    /// Not expressible on Windows.
    Unsupported,
}

fn parse_mode(mode: &str) -> Mode {
    let n = mode.len();
    if (3..=4).contains(&n) && mode.bytes().all(|b| b.is_ascii_digit()) {
        let owner = mode.as_bytes()[n - 3] - b'0';
        return Mode::Set(owner & 0o2 != 0);
    }
    let idx = match mode.find(['+', '-']) {
        Some(i) => i,
        None => return Mode::Unsupported,
    };
    let who = &mode[..idx];
    let add = mode.as_bytes()[idx] == b'+';
    if &mode[idx + 1..] != "w" {
        return Mode::Unsupported;
    }
    if who.is_empty() || who.contains('u') || who.contains('a') {
        Mode::Set(add)
    } else if who.chars().all(|c| c == 'g' || c == 'o') {
        Mode::Noop
    } else {
        Mode::Unsupported
    }
}

fn set_readonly(path: &str, readonly: bool) -> Result<(), String> {
    let w = util::wide(path);
    let attrs = unsafe { GetFileAttributesW(w.as_ptr()) };
    if attrs == INVALID_ATTR {
        return Err(format!("cannot access '{}': {}", path, util::last_error()));
    }
    let new = if readonly {
        attrs | FILE_ATTRIBUTE_READONLY
    } else {
        attrs & !FILE_ATTRIBUTE_READONLY
    };
    if new != attrs && unsafe { SetFileAttributesW(w.as_ptr(), new) } == 0 {
        return Err(format!(
            "changing permissions of '{}': {}",
            path,
            util::last_error()
        ));
    }
    Ok(())
}

fn walk(path: &std::path::Path, recursive: bool, f: &mut dyn FnMut(&std::path::Path)) {
    f(path);
    if recursive
        && path.is_dir()
        && let Ok(rd) = std::fs::read_dir(path)
    {
        for e in rd.flatten() {
            walk(&e.path(), recursive, f);
        }
    }
}

pub fn run_chmod(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", CHMOD_HELP);
        return util::OK;
    }
    let mut recursive = false;
    let mut verbose = false;
    let mut rest: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "-R" | "--recursive" => recursive = true,
            "-v" | "--verbose" => verbose = true,
            s => rest.push(s),
        }
    }
    if rest.len() < 2 {
        return util::usage_err(prog, "usage: chmod [-R] [-v] MODE FILE...");
    }
    let writable = match parse_mode(rest[0]) {
        Mode::Set(w) => w,
        Mode::Noop => return util::OK,
        Mode::Unsupported => {
            return util::unsupported(
                prog,
                &format!("mode '{}'", rest[0]),
                "Only u+w / u-w (read-only attribute) is supported; use icacls for ACLs",
            );
        }
    };
    let mut code = util::OK;
    for f in &rest[1..] {
        let p = std::path::Path::new(f);
        if !p.exists() {
            eprintln!("{}: cannot access '{}': No such file or directory", prog, f);
            code = util::FAIL;
            continue;
        }
        walk(p, recursive, &mut |path| {
            let s = path.to_string_lossy().into_owned();
            match set_readonly(&s, !writable) {
                Ok(()) if verbose => println!(
                    "mode of '{}' changed (read-only {})",
                    s,
                    if writable { "off" } else { "on" }
                ),
                Ok(()) => {}
                Err(e) => {
                    eprintln!("{}: {}", prog, e);
                    code = util::FAIL;
                }
            }
        });
    }
    code
}

pub fn run_chown(prog: &str, _args: &[String]) -> i32 {
    util::unsupported(
        prog,
        "chown",
        "Windows owners are SIDs, not UID:GID pairs; use icacls /setowner",
    )
}

pub fn run_mount(prog: &str, _args: &[String]) -> i32 {
    util::unsupported(
        prog,
        "mount",
        "Use mountvol, subst or the Disk Management snap-in",
    )
}

pub fn run_umount(prog: &str, _args: &[String]) -> i32 {
    util::unsupported(
        prog,
        "umount",
        "Use mountvol /D, subst /D or Disk Management",
    )
}

pub fn run_locate(prog: &str, _args: &[String]) -> i32 {
    util::unsupported(
        prog,
        "locate",
        "No file database exists; use Windows Search or: Get-ChildItem -Recurse -Filter NAME",
    )
}

pub fn run_htop(prog: &str, _args: &[String]) -> i32 {
    util::unsupported(
        prog,
        "htop",
        "Interactive TUI is not provided; use: top -b -n 1",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(parse_mode("u+w"), Mode::Set(true));
        assert_eq!(parse_mode("u-w"), Mode::Set(false));
        assert_eq!(parse_mode("-w"), Mode::Set(false));
        assert_eq!(parse_mode("644"), Mode::Set(true));
        assert_eq!(parse_mode("444"), Mode::Set(false));
        assert_eq!(parse_mode("0755"), Mode::Set(true));
        assert_eq!(parse_mode("g-w"), Mode::Noop);
        assert_eq!(parse_mode("+x"), Mode::Unsupported);
        assert_eq!(parse_mode("u+rx"), Mode::Unsupported);
    }
}
