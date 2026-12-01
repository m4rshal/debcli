//! free: memory usage from GlobalMemoryStatusEx, laid out like procps `free`.
//! Mapping: used = total - available; free = available (Windows has no separate
//! "free" that excludes standby cache); shared and buff/cache are 0 (not reported
//! in the same form by Windows). Swap = page file minus physical memory (Windows
//! commit limit model).

use crate::util;
use std::thread::sleep;
use std::time::Duration;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const HELP: &str = "\
Usage: free [-b|-k|-m|-g|-h] [-t] [-s SECONDS] [-c COUNT]
  -b bytes  -k KiB (default)  -m MiB  -g GiB  -h human-readable
  -t        print a total line
  -s N      repeat every N seconds      -c N  stop after N reports";

#[derive(Clone, Copy)]
enum Unit {
    Bytes,
    Kib,
    Mib,
    Gib,
    Human,
}

struct Mem {
    total: u64,
    avail: u64,
    pf_total: u64,
    pf_avail: u64,
}

fn read_mem() -> Option<Mem> {
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Some(Mem {
        total: m.ullTotalPhys,
        avail: m.ullAvailPhys,
        pf_total: m.ullTotalPageFile,
        pf_avail: m.ullAvailPageFile,
    })
}

fn fmt(bytes: u64, unit: Unit) -> String {
    match unit {
        Unit::Bytes => bytes.to_string(),
        Unit::Kib => (bytes / 1024).to_string(),
        Unit::Mib => (bytes / (1024 * 1024)).to_string(),
        Unit::Gib => (bytes / (1024 * 1024 * 1024)).to_string(),
        Unit::Human => util::human_iec(bytes),
    }
}

fn print_report(m: &Mem, unit: Unit, total_line: bool) {
    let used = m.total.saturating_sub(m.avail);
    let swap_total = m.pf_total.saturating_sub(m.total);
    let swap_used = (m.pf_total.saturating_sub(m.pf_avail))
        .saturating_sub(m.total.saturating_sub(m.avail))
        .min(swap_total);
    let swap_free = swap_total.saturating_sub(swap_used);

    println!(
        "{:<7}{:>12}{:>12}{:>12}{:>12}{:>12}{:>12}",
        "", "total", "used", "free", "shared", "buff/cache", "available"
    );
    println!(
        "{:<7}{:>12}{:>12}{:>12}{:>12}{:>12}{:>12}",
        "Mem:",
        fmt(m.total, unit),
        fmt(used, unit),
        fmt(m.avail, unit),
        fmt(0, unit),
        fmt(0, unit),
        fmt(m.avail, unit)
    );
    println!(
        "{:<7}{:>12}{:>12}{:>12}",
        "Swap:",
        fmt(swap_total, unit),
        fmt(swap_used, unit),
        fmt(swap_free, unit)
    );
    if total_line {
        let tt = m.total + swap_total;
        let tu = used + swap_used;
        let tf = m.avail + swap_free;
        println!(
            "{:<7}{:>12}{:>12}{:>12}",
            "Total:",
            fmt(tt, unit),
            fmt(tu, unit),
            fmt(tf, unit)
        );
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
        match read_mem() {
            Some(m) => print_report(&m, unit, total),
            None => {
                return util::err_ret(
                    prog,
                    format!("GlobalMemoryStatusEx failed: {}", util::last_error()),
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
