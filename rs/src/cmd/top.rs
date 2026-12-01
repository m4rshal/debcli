//! top: batch-mode process monitor (top -b). Interactive (curses) mode is not supported.
//! %CPU is measured over the sampling interval (two samples, -d seconds apart), per logical CPU
//! like procps (100 = one full CPU). Load average does not exist on Windows and prints n/a.
//! PR, NI, SHR and S have no Windows equivalent and print "-".

use crate::procs::{self, Info};
use crate::util;
use std::collections::HashMap;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

const HELP: &str = "\
Usage: top -b [-n COUNT] [-d SECONDS] [-o cpu|mem|pid] [-c] [-p PID,...]
  -b        batch mode (required; interactive mode is not supported)
  -n N      number of iterations (default: unlimited)
  -d S      delay between samples in seconds (default 3)
  -o KEY    sort key: cpu (default), mem, pid
  -c        show full command line
  -p LIST   only these PIDs";

#[derive(Clone, Copy, PartialEq)]
enum SortKey {
    Cpu,
    Mem,
    Pid,
}

fn mem_status() -> Option<MEMORYSTATUSEX> {
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        None
    } else {
        Some(m)
    }
}

fn mib(b: u64) -> String {
    format!("{:.1}", b as f64 / (1024.0 * 1024.0))
}

fn uptime_text() -> String {
    let secs = unsafe { GetTickCount64() } / 1000;
    let (d, h, m) = (secs / 86400, (secs / 3600) % 24, (secs / 60) % 60);
    if d > 0 {
        format!(
            "up {} day{}, {:02}:{:02}",
            d,
            if d == 1 { "" } else { "s" },
            h,
            m
        )
    } else {
        format!("up {:02}:{:02}", h, m)
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let mut batch = false;
    let mut iterations: Option<u64> = None;
    let mut delay = 3.0f64;
    let mut sort = SortKey::Cpu;
    let mut full = false;
    let mut pids: Option<Vec<u32>> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-b" => batch = true,
            "-c" => full = true,
            "-n" | "-d" | "-o" | "-p" => {
                let v = match it.next() {
                    Some(v) => v,
                    None => return util::usage_err(prog, format!("option {} needs a value", a)),
                };
                match a.as_str() {
                    "-n" => match v.parse() {
                        Ok(n) => iterations = Some(n),
                        Err(_) => return util::usage_err(prog, "invalid -n value"),
                    },
                    "-d" => match v.parse::<f64>() {
                        Ok(d) if d > 0.0 => delay = d,
                        _ => return util::usage_err(prog, "invalid -d value"),
                    },
                    "-o" => {
                        sort = match v.as_str() {
                            "cpu" | "%CPU" => SortKey::Cpu,
                            "mem" | "%MEM" => SortKey::Mem,
                            "pid" => SortKey::Pid,
                            _ => return util::usage_err(prog, format!("unknown sort key '{}'", v)),
                        }
                    }
                    _ => {
                        let mut list = Vec::new();
                        for p in v.split(',').filter(|s| !s.is_empty()) {
                            match p.parse::<u32>() {
                                Ok(n) => list.push(n),
                                Err(_) => {
                                    return util::usage_err(prog, format!("invalid PID '{}'", p));
                                }
                            }
                        }
                        pids = Some(list);
                    }
                }
            }
            s => return util::usage_err(prog, format!("unknown option '{}'", s)),
        }
    }
    if !batch {
        return util::unsupported(prog, "interactive mode", "Use: top -b -n 1");
    }

    let mut iter = 0u64;
    loop {
        iter += 1;
        let first = procs::gather(pids.as_deref());
        let sys_first = procs::system_times();
        let t0 = Instant::now();
        sleep(Duration::from_secs_f64(delay));
        let elapsed_100ns = t0.elapsed().as_secs_f64() * 1e7;
        let second = procs::gather(pids.as_deref());
        let sys_second = procs::system_times();
        let now = procs::now_filetime();

        // per-process CPU over the interval: match by pid and creation time (pid reuse safe)
        let before: HashMap<(u32, u64), u64> = first
            .iter()
            .filter_map(|p| Some(((p.pid, p.creation?), p.cpu_100ns?)))
            .collect();
        let mut rows: Vec<(Info, f64)> = second
            .into_iter()
            .map(|p| {
                let pcpu = match (
                    p.creation,
                    p.cpu_100ns,
                    before.get(&(p.pid, p.creation.unwrap_or(0))),
                ) {
                    (Some(_), Some(now_cpu), Some(prev)) if elapsed_100ns > 0.0 => {
                        (now_cpu.saturating_sub(*prev)) as f64 * 100.0 / elapsed_100ns
                    }
                    _ => procs::lifetime_cpu_percent(&p, now),
                };
                (p, pcpu)
            })
            .collect();
        let total_kb = procs::total_phys_kb();
        let pmem = |p: &Info| match p.rss_kb {
            Some(r) if total_kb > 0 => r as f64 * 100.0 / total_kb as f64,
            _ => 0.0,
        };
        match sort {
            SortKey::Cpu => {
                rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
            }
            SortKey::Mem => rows.sort_by(|a, b| {
                pmem(&b.0)
                    .partial_cmp(&pmem(&a.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            SortKey::Pid => rows.sort_by_key(|r| r.0.pid),
        }

        let clock = procs::local_hms(now);
        println!(
            "top - {} {}, load average: n/a (Windows has no load average)",
            clock,
            uptime_text()
        );
        println!("Tasks: {} total", rows.len());
        if let (Some(a), Some(b)) = (sys_first, sys_second) {
            let idle = b.0.saturating_sub(a.0) as f64;
            let total = (b.1 + b.2).saturating_sub(a.1 + a.2) as f64;
            let busy = if total > 0.0 {
                (total - idle).max(0.0) * 100.0 / total
            } else {
                0.0
            };
            println!("%Cpu(s): {:>5.1} busy, {:>5.1} idle", busy, 100.0 - busy);
        }
        if let Some(m) = mem_status() {
            let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
            println!(
                "MiB Mem : {:>10} total, {:>10} free, {:>10} used, {:>10} buff/cache",
                mib(m.ullTotalPhys),
                mib(m.ullAvailPhys),
                mib(used),
                mib(0)
            );
            let swap_total = m.ullTotalPageFile.saturating_sub(m.ullTotalPhys);
            let swap_free = m
                .ullAvailPageFile
                .saturating_sub(m.ullAvailPhys)
                .min(swap_total);
            let swap_used = swap_total.saturating_sub(swap_free);
            println!(
                "MiB Swap: {:>10} total, {:>10} free, {:>10} used. {:>10} avail Mem",
                mib(swap_total),
                mib(swap_free),
                mib(swap_used),
                mib(m.ullAvailPhys)
            );
        }
        println!();
        println!(
            "{:>7} {:<12} {:>3} {:>3} {:>9} {:>9} {:>9} {:>1} {:>6} {:>6} {:>10} COMMAND",
            "PID", "USER", "PR", "NI", "VIRT", "RES", "SHR", "S", "%CPU", "%MEM", "TIME+"
        );
        for (p, pcpu) in rows.iter().take(200) {
            let cmd = if full { p.command() } else { p.short_name() };
            println!(
                "{:>7} {:<12} {:>3} {:>3} {:>9} {:>9} {:>9} {:>1} {:>6.1} {:>6.1} {:>10} {}",
                p.pid,
                p.user.clone().unwrap_or_else(|| "?".into()),
                "-",
                "-",
                p.vsz_kb
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into()),
                p.rss_kb
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into()),
                "-",
                "-",
                pcpu,
                pmem(p),
                p.cpu_100ns
                    .map(procs::cpu_time_text)
                    .unwrap_or_else(|| "-".into()),
                cmd
            );
        }
        println!();
        if let Some(n) = iterations
            && iter >= n
        {
            break;
        }
    }
    util::OK
}
