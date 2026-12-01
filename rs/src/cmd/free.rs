//! free: memory usage laid out like procps `free`, with Windows semantics (F08).
//!   total      installed physical memory
//!   used       total - available
//!   free       "-": Windows' strict free list is not readable without administrator rights
//!   shared     "-": Windows has no equivalent counter
//!   buff/cache system cache (Windows "Cache Bytes"); includes standby pages
//!   available  Windows "Available" (free + standby + zeroed)
//!   Swap       page files only, from NtQuerySystemInformation (measured in-use pages)
//! `-w` adds Windows-only rows: commit charge/limit and each page file.

use crate::mem::{self, Memory};
use crate::util;
use std::thread::sleep;
use std::time::Duration;

const HELP: &str = "\
Usage: free [-b|-k|-m|-g|-h] [-t] [-w] [-s SECONDS] [-c COUNT]
  -b bytes  -k KiB (default)  -m MiB  -g GiB  -h human-readable
  -t        print a total line
  -w        Windows-only detail: commit charge and each page file
  -s N      repeat every N seconds      -c N  stop after N reports
'-' means the value is not available from Windows without administrator rights or has no
Windows equivalent. It is never printed as 0.";

#[derive(Clone, Copy)]
enum Unit {
    Bytes,
    Kib,
    Mib,
    Gib,
    Human,
}

/// Formats a byte value, or "-" when the value is not available.
fn fmt(bytes: Option<u64>, unit: Unit) -> String {
    match bytes {
        None => "-".to_string(),
        Some(b) => match unit {
            Unit::Bytes => b.to_string(),
            Unit::Kib => (b / 1024).to_string(),
            Unit::Mib => (b / (1024 * 1024)).to_string(),
            Unit::Gib => (b / (1024 * 1024 * 1024)).to_string(),
            Unit::Human => util::human_iec(b),
        },
    }
}

fn print_report(m: &Memory, unit: Unit, total_line: bool, windows: bool) {
    let used = m.used_phys();
    let swap_total = m.swap_total();
    let swap_used = m.swap_used();
    let swap_free = m.swap_free();

    println!(
        "{:<7}{:>12}{:>12}{:>12}{:>12}{:>12}{:>12}",
        "", "total", "used", "free", "shared", "buff/cache", "available"
    );
    println!(
        "{:<7}{:>12}{:>12}{:>12}{:>12}{:>12}{:>12}",
        "Mem:",
        fmt(Some(m.total_phys), unit),
        fmt(Some(used), unit),
        fmt(None, unit),
        fmt(None, unit),
        fmt(Some(m.cache), unit),
        fmt(Some(m.avail_phys), unit)
    );
    println!(
        "{:<7}{:>12}{:>12}{:>12}",
        "Swap:",
        fmt(Some(swap_total), unit),
        fmt(Some(swap_used), unit),
        fmt(Some(swap_free), unit)
    );
    if total_line {
        println!(
            "{:<7}{:>12}{:>12}{:>12}",
            "Total:",
            fmt(Some(m.total_phys + swap_total), unit),
            fmt(Some(used + swap_used), unit),
            fmt(Some(m.avail_phys + swap_free), unit)
        );
    }
    if windows {
        println!(
            "{:<7}{:>12}{:>12}{:>12}",
            "Commit:",
            fmt(Some(m.commit_total), unit),
            fmt(Some(m.commit_limit.saturating_sub(m.commit_total)), unit),
            fmt(Some(m.commit_limit), unit)
        );
        println!("{:<7}{:>12}{:>12}{:>12}", "", "charge", "headroom", "limit");
        for p in &m.pagefiles {
            println!(
                "Pagefile {}  total {}  used {}  peak {}",
                p.name,
                fmt(Some(p.total), unit),
                fmt(Some(p.used), unit),
                fmt(Some(p.peak), unit)
            );
        }
        println!("standby list and free list: - (administrator rights required; not printed)");
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    // Only --help: -h means human-readable for free.
    if args.iter().any(|a| a == "--help") {
        println!("{}", HELP);
        return util::OK;
    }
    let mut unit = Unit::Kib;
    let mut total = false;
    let mut windows = false;
    let mut seconds: Option<u64> = None;
    let mut count: Option<u64> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-b" => unit = Unit::Bytes,
            "-k" => unit = Unit::Kib,
            "-m" => unit = Unit::Mib,
            "-g" => unit = Unit::Gib,
            "-h" | "--human" => unit = Unit::Human,
            "-t" | "--total" => total = true,
            "-w" | "--wide" => windows = true,
            "-s" | "-c" => {
                let v = match it.next().and_then(|v| v.parse::<u64>().ok()) {
                    Some(v) => v,
                    None => return util::usage_err(prog, format!("option {} needs a number", a)),
                };
                if a == "-s" {
                    seconds = Some(v);
                } else {
                    count = Some(v);
                }
            }
            s => return util::usage_err(prog, format!("unknown option '{}'", s)),
        }
    }
    let mut done = 0u64;
    loop {
        match mem::read() {
            Some(m) => print_report(&m, unit, total, windows),
            None => {
                return util::err_ret(
                    prog,
                    format!("memory query failed: {}", util::last_error()),
                    util::FAIL,
                );
            }
        }
        done += 1;
        match seconds {
            Some(s) if count.is_none_or(|c| done < c) => {
                println!();
                sleep(Duration::from_secs(s));
            }
            _ => break,
        }
    }
    util::OK
}
