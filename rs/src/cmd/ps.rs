//! ps: process status in the three procps layouts (BSD `aux`, SysV `-ef`, default) plus -o.
//! Windows mapping: USER = token owner, VSZ = commit charge, RSS = working set,
//! %CPU = lifetime average (procps definition), START/STIME = local creation time,
//! TIME = total CPU time. TTY is "?" and STAT is "-" (Windows has no tty or process state
//! equivalent). COMMAND is the real command line when readable, else the image path.

use crate::procs::{self, Info};
use crate::util;

const HELP: &str = "\
Usage: ps [aux | -ef | -e | -A | -a | -x] [-p PID,...] [-C NAME,...] [-o FIELDS] [--no-headers]
  (no options)  processes in the current terminal session: PID TTY TIME CMD
  aux           BSD layout, all processes
  -ef, -e, -A   SysV layout, all processes
  -o FIELDS     comma list of: pid ppid user comm args pcpu pmem vsz rss stime time sess
Notes: TTY is '?' and STAT is '-' on Windows.";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Default,
    Bsd,
    Sysv,
}

fn fmt_time(i: &Info) -> String {
    i.cpu_100ns
        .map(procs::cpu_time_text)
        .unwrap_or_else(|| "-".into())
}

fn field(name: &str, i: &Info, total_kb: u64, now: u64) -> Option<(String, String, bool)> {
    // (header, value, right-aligned)
    let pmem = match (i.rss_kb, total_kb) {
        (Some(r), t) if t > 0 => format!("{:.1}", r as f64 * 100.0 / t as f64),
        _ => "-".into(),
    };
    let pcpu = format!("{:.1}", procs::lifetime_cpu_percent(i, now));
    let start = i
        .creation
        .map(procs::local_hhmm)
        .unwrap_or_else(|| "-".into());
    let user = i.user.clone().unwrap_or_else(|| "?".into());
    Some(match name {
        "pid" => ("PID".into(), i.pid.to_string(), true),
        "ppid" => ("PPID".into(), i.ppid.to_string(), true),
        "user" => ("USER".into(), user, false),
        "uid" => ("UID".into(), user, false),
        "comm" => ("COMMAND".into(), i.short_name(), false),
        "args" | "cmd" => ("COMMAND".into(), i.command(), false),
        "pcpu" => ("%CPU".into(), pcpu, true),
        "pmem" => ("%MEM".into(), pmem, true),
        "vsz" => (
            "VSZ".into(),
            i.vsz_kb
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        "rss" => (
            "RSS".into(),
            i.rss_kb
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        "stime" => ("STIME".into(), start, false),
        "start" => ("START".into(), start, false),
        "stat" => ("STAT".into(), "-".into(), false),
        "time" => ("TIME".into(), fmt_time(i), false),
        "tty" => ("TT".into(), "?".into(), false),
        "sess" | "session" => (
            "SESS".into(),
            i.session
                .map(|s| s.to_string())
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        _ => return None,
    })
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let mut mode = Mode::Default;
    let mut all = false;
    let mut pids: Option<Vec<u32>> = None;
    let mut names: Option<Vec<String>> = None;
    let mut custom: Option<Vec<String>> = None;
    let mut headers = true;
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--no-headers" | "--no-heading" => headers = false,
            "-p" | "-q" => {
                let v = join_args(&mut it);
                if v.is_empty() {
                    return util::usage_err(prog, "option -p needs a PID list");
                }
                let mut list = Vec::new();
                for p in v.split(',').filter(|s| !s.is_empty()) {
                    match p.trim().parse::<u32>() {
                        Ok(n) => list.push(n),
                        Err(_) => return util::usage_err(prog, format!("invalid PID '{}'", p)),
                    }
                }
                pids = Some(list);
                all = true;
            }
            "-C" => {
                let v = join_args(&mut it);
                if v.is_empty() {
                    return util::usage_err(prog, "option -C needs a name list");
                }
                names = Some(
                    v.split(',')
                        .map(|s| s.trim_end_matches(".exe").to_ascii_lowercase())
                        .collect(),
                );
                all = true;
            }
            "-o" => {
                let v = join_args(&mut it);
                if v.is_empty() {
                    return util::usage_err(prog, "option -o needs a field list");
                }
                custom = Some(
                    v.split(',')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .collect(),
                );
            }
            "-e" | "-A" => {
                mode = Mode::Sysv;
                all = true;
            }
            "-ef" | "-fe" | "-ea" | "-Ef" | "-eF" => {
                mode = Mode::Sysv;
                all = true;
            }
            "-f" => mode = Mode::Sysv,
            "aux" | "-aux" | "axu" | "-axu" => {
                mode = Mode::Bsd;
                all = true;
            }
            "a" | "x" | "-a" | "-x" => all = true,
            "-h" | "--help" => unreachable!(),
            s => return util::usage_err(prog, format!("unknown option or argument '{}'", s)),
        }
    }

    let session = procs::my_session();
    let mut rows: Vec<Info> = procs::gather(pids.as_deref());
    let shell_view = pids.is_none() && !all && mode == Mode::Default && names.is_none();
    let chain = if shell_view {
        ancestor_chain()
    } else {
        Default::default()
    };
    rows.retain(|p| {
        if let Some(ns) = &names
            && !ns.iter().any(|n| n.eq_ignore_ascii_case(&p.short_name()))
        {
            return false;
        }
        if shell_view {
            return p.session == session
                && (chain.contains(&p.pid) || p.ppid == std::process::id());
        }
        true
    });
    rows.sort_by_key(|p| p.pid);

    let total_kb = procs::total_phys_kb();
    let now = procs::now_filetime();

    // Column layout: (field name, width, right-aligned)
    let spec: Vec<(&str, usize, bool)> = if let Some(c) = &custom {
        c.iter().map(|f| (f.as_str(), 0, false)).collect()
    } else {
        match mode {
            Mode::Bsd => vec![
                ("user", 10, false),
                ("pid", 7, true),
                ("pcpu", 5, true),
                ("pmem", 5, true),
                ("vsz", 9, true),
                ("rss", 7, true),
                ("tty", 8, false),
                ("stat", 4, false),
                ("start", 6, false),
                ("time", 9, true),
                ("args", 0, false),
            ],
            Mode::Sysv => vec![
                ("uid", 10, false),
                ("pid", 7, true),
                ("ppid", 7, true),
                ("pcpu", 2, true),
                ("stime", 6, false),
                ("tty", 8, false),
                ("time", 9, true),
                ("args", 0, false),
            ],
            Mode::Default => vec![
                ("pid", 7, true),
                ("tty", 8, false),
                ("time", 9, true),
                ("comm", 0, false),
            ],
        }
    };
    let valid = rows.first().is_none_or(|p| field("pid", p, 0, 0).is_some());
    if !valid {
        return util::OK;
    }
    if let Some(c) = &custom {
        for f in c {
            if field(f, &Info::default(), 0, 0).is_none() {
                return util::usage_err(prog, format!("unknown output field '{}'", f));
            }
        }
    }

    if headers {
        let mut line = String::new();
        for (idx, (name, w, right)) in spec.iter().enumerate() {
            let p = Info::default();
            let (h, _, _) = field(name, &p, 0, 0).unwrap_or(("?".into(), String::new(), false));
            push_cell(&mut line, &h, *w, *right, idx == spec.len() - 1);
        }
        println!("{}", line);
    }
    for p in &rows {
        let mut line = String::new();
        for (idx, (name, w, right)) in spec.iter().enumerate() {
            let (_, v, _) =
                field(name, p, total_kb, now).unwrap_or(("?".into(), "-".into(), false));
            let r = *right
                || custom.is_some()
                    && matches!(
                        *name,
                        "pid" | "ppid" | "pcpu" | "pmem" | "vsz" | "rss" | "sess"
                    );
            push_cell(&mut line, &v, *w, r, idx == spec.len() - 1);
        }
        println!("{}", line.trim_end());
    }
    util::OK
}

fn push_cell(line: &mut String, text: &str, width: usize, right: bool, last: bool) {
    if last || width == 0 {
        if !line.is_empty() && !line.ends_with(' ') {
            line.push(' ');
        }
        line.push_str(text);
        return;
    }
    let cell = if right {
        format!("{:>w$}", text, w = width)
    } else {
        format!("{:<w$}", text, w = width)
    };
    if !line.is_empty() {
        line.push(' ');
    }
    line.push_str(&cell);
}

/// This process and its ancestors, stopping before the desktop shell (explorer), so the
/// default `ps` view approximates "processes of this terminal" like procps does per tty.
fn ancestor_chain() -> std::collections::HashSet<u32> {
    let snap = procs::snapshot();
    let by_pid: std::collections::HashMap<u32, (u32, String)> = snap
        .iter()
        .map(|e| (e.pid, (e.ppid, e.short_name())))
        .collect();
    let mut set = std::collections::HashSet::new();
    let mut cur = std::process::id();
    for _ in 0..32 {
        match by_pid.get(&cur) {
            Some((pp, name)) if !name.eq_ignore_ascii_case("explorer") => {
                set.insert(cur);
                if *pp == 0 || *pp == cur {
                    break;
                }
                cur = *pp;
            }
            _ => break,
        }
    }
    set
}

/// Gathers a list option value. PowerShell passes `pid,comm` as two arguments, so every
/// following argument that does not start with '-' belongs to the same list.
fn join_args(it: &mut std::iter::Peekable<std::slice::Iter<'_, String>>) -> String {
    let mut parts: Vec<String> = Vec::new();
    while let Some(next) = it.peek() {
        if next.starts_with('-') {
            break;
        }
        parts.push(
            it.next()
                .map(|s| s.trim_end_matches(',').to_string())
                .unwrap_or_default(),
        );
    }
    parts.join(",")
}
