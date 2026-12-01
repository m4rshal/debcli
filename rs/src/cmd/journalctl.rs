//! journalctl: reads a Windows Event Log channel (default "System") through the Evt* API and
//! prints journal-style lines:  "Dec 01 12:34:56 HOST Provider[pid]: message".
//! Mapping: unit (-u) matches the provider name or message text (case-insensitive);
//! priority (-p) maps to Windows event levels; the process id comes from the event's
//! Execution element. Not supported: --since/--until, -b (boot), -k, -o (output formats).

use crate::util;
use std::thread::sleep;
use std::time::Duration;
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows_sys::Win32::System::EventLog::{
    EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
    EvtRenderEventXml,
};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};

const HELP: &str = "\
Usage: journalctl [-n N] [-r] [-f] [-u UNIT] [-p PRIORITY] [--channel NAME] [--no-pager] [-q]
  -n N            show the last N entries
  -r              newest first
  -f              follow new entries (poll every 2 seconds)
  -u UNIT         entries whose provider or text mentions UNIT
  -p PRIORITY     0-7 or emerg|alert|crit|err|warning|notice|info|debug (maps to Windows levels)
  --channel NAME  event log channel (default: System; e.g. Application, Setup)
Not supported on Windows: --since/--until, -b, -k, -o formats.";

struct Entry {
    record: u64,
    time_iso: String,
    provider: String,
    pid: u32,
    text: String,
}

fn attr(xml: &str, element: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{} ", element))?;
    let seg = &xml[start..];
    let end = seg.find('>')?;
    let head = &seg[..end];
    for q in ['\'', '"'] {
        let key = format!("{}={}", name, q);
        if let Some(p) = head.find(&key) {
            let v = &head[p + key.len()..];
            return v.find(q).map(|e| v[..e].to_string());
        }
    }
    None
}

fn tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = xml.find(&format!("<{}>", tag))? + tag.len() + 2;
    let close = xml[open..].find(&format!("</{}>", tag))?;
    Some(xml[open..open + close].to_string())
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse(xml: &str) -> Entry {
    let provider = attr(xml, "Provider", "Name").unwrap_or_default();
    let time_iso = attr(xml, "TimeCreated", "SystemTime").unwrap_or_default();
    let pid = attr(xml, "Execution", "ProcessID")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let record = tag_text(xml, "EventRecordID")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    // Message: concatenated EventData values (the rendered message text needs publisher
    // metadata, which is not loaded here).
    let mut parts: Vec<String> = Vec::new();
    if let Some(ed) = xml.find("<EventData") {
        let mut rest = &xml[ed..];
        while let Some(s) = rest.find("<Data") {
            let seg = &rest[s..];
            let gt = match seg.find('>') {
                Some(g) => g,
                None => break,
            };
            if seg[..gt].ends_with('/') {
                rest = &seg[gt + 1..];
                continue;
            }
            let body = &seg[gt + 1..];
            match body.find("</Data>") {
                Some(e) => {
                    let v = unescape(&body[..e]);
                    if !v.is_empty() {
                        parts.push(v);
                    }
                    rest = &body[e + 7..];
                }
                None => break,
            }
        }
    }
    Entry {
        record,
        time_iso,
        provider,
        pid,
        text: parts.join(" "),
    }
}

/// "2026-12-01T03:34:56.1234567Z" (UTC) -> "Dec 01 12:34:56" (local time).
fn journal_time(iso: &str) -> String {
    let bytes = iso.as_bytes();
    if bytes.len() < 19 {
        return iso.to_string();
    }
    let num = |a: usize, b: usize| iso[a..b].parse::<u16>().unwrap_or(0);
    let st_utc = SYSTEMTIME {
        wYear: num(0, 4),
        wMonth: num(5, 7),
        wDay: num(8, 10),
        wHour: num(11, 13),
        wMinute: num(14, 16),
        wSecond: num(17, 19),
        wMilliseconds: 0,
        wDayOfWeek: 0,
    };
    unsafe {
        let mut utc: FILETIME = std::mem::zeroed();
        let mut local: FILETIME = std::mem::zeroed();
        let mut st: SYSTEMTIME = std::mem::zeroed();
        if SystemTimeToFileTime(&st_utc, &mut utc) == 0
            || FileTimeToLocalFileTime(&utc, &mut local) == 0
        {
            return iso.to_string();
        }
        FileTimeToSystemTime(&local, &mut st);
        const MON: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        format!(
            "{} {:02} {:02}:{:02}:{:02}",
            MON[(st.wMonth as usize).clamp(1, 12) - 1],
            st.wDay,
            st.wHour,
            st.wMinute,
            st.wSecond
        )
    }
}

/// Runs an event query; returns up to `max` events (newest first when `reverse`).
fn query(channel: &str, xpath: &str, reverse: bool, max: usize) -> Result<Vec<Entry>, String> {
    let flags = EvtQueryChannelPath | if reverse { EvtQueryReverseDirection } else { 0 };
    let h = unsafe {
        EvtQuery(
            0,
            util::wide(channel).as_ptr(),
            util::wide(xpath).as_ptr(),
            flags,
        )
    };
    if h == 0 {
        return Err(format!(
            "cannot open channel '{}': {}",
            channel,
            util::last_error()
        ));
    }
    let mut out = Vec::new();
    let mut events = [0isize; 16];
    'outer: loop {
        let mut returned: u32 = 0;
        let ok = unsafe {
            EvtNext(
                h,
                events.len() as u32,
                events.as_mut_ptr(),
                1000,
                0,
                &mut returned,
            )
        };
        if ok == 0 || returned == 0 {
            break;
        }
        for ev in &events[..returned as usize] {
            let mut used: u32 = 0;
            let mut count: u32 = 0;
            unsafe {
                EvtRender(
                    0,
                    *ev,
                    EvtRenderEventXml,
                    0,
                    std::ptr::null_mut(),
                    &mut used,
                    &mut count,
                )
            };
            let mut buf = vec![0u16; (used as usize) / 2 + 1];
            let ok = unsafe {
                EvtRender(
                    0,
                    *ev,
                    EvtRenderEventXml,
                    (buf.len() * 2) as u32,
                    buf.as_mut_ptr() as *mut _,
                    &mut used,
                    &mut count,
                )
            };
            unsafe { EvtClose(*ev) };
            if ok != 0 {
                out.push(parse(&util::from_wide(&buf)));
            }
            if out.len() >= max {
                break 'outer;
            }
        }
    }
    unsafe { EvtClose(h) };
    Ok(out)
}

fn priority_level(p: &str) -> Option<u8> {
    // Windows levels: 1 critical, 2 error, 3 warning, 4 information, 5 verbose
    Some(match p.to_ascii_lowercase().as_str() {
        "0" | "emerg" | "1" | "alert" | "2" | "crit" => 1,
        "3" | "err" | "error" => 2,
        "4" | "warning" | "warn" => 3,
        "5" | "notice" | "6" | "info" => 4,
        "7" | "debug" => 5,
        _ => return None,
    })
}

fn print_entry(e: &Entry, host: &str) {
    let who = if e.pid > 0 {
        format!("{}[{}]", e.provider, e.pid)
    } else {
        e.provider.clone()
    };
    println!("{} {} {}: {}", journal_time(&e.time_iso), host, who, e.text);
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let mut n: Option<usize> = None;
    let mut reverse = false;
    let mut follow = false;
    let mut unit: Option<String> = None;
    let mut level: Option<u8> = None;
    let mut channel = "System".to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-r" | "--reverse" => reverse = true,
            "-f" | "--follow" => follow = true,
            "--no-pager" | "-q" | "--quiet" | "--no-hostname" => {}
            "-n" | "--lines" => match it.next().and_then(|v| v.parse().ok()) {
                Some(v) => n = Some(v),
                None => return util::usage_err(prog, "-n needs a number"),
            },
            "-u" | "--unit" => match it.next() {
                Some(v) => unit = Some(v.trim_end_matches(".service").to_string()),
                None => return util::usage_err(prog, "-u needs a unit name"),
            },
            "-p" | "--priority" => match it.next().and_then(|v| priority_level(v)) {
                Some(l) => level = Some(l),
                None => return util::usage_err(prog, "invalid priority"),
            },
            "--channel" => match it.next() {
                Some(v) => channel = v.clone(),
                None => return util::usage_err(prog, "--channel needs a name"),
            },
            s if s.starts_with("--channel=") => channel = s["--channel=".len()..].to_string(),
            s if s.starts_with("--since") || s.starts_with("--until") => {
                return util::unsupported(
                    prog,
                    s,
                    "use Get-WinEvent -FilterHashtable with StartTime/EndTime",
                );
            }
            "-b" | "--boot" | "-k" | "--dmesg" => {
                return util::unsupported(
                    prog,
                    a,
                    "Windows has no boot or kernel journal here; use -u or --channel",
                );
            }
            s if s.starts_with("-o") || s.starts_with("--output") => {
                return util::unsupported(
                    prog,
                    "output formats",
                    "only the default short format is available",
                );
            }
            s => return util::usage_err(prog, format!("unknown option '{}'", s)),
        }
    }

    let mut conds: Vec<String> = Vec::new();
    if let Some(l) = level {
        conds.push(format!("Level<={}", l));
    }
    let xpath = if conds.is_empty() {
        "*".to_string()
    } else {
        format!("*[System[{}]]", conds.join(" and "))
    };

    let mut entries = match query(&channel, &xpath, true, n.unwrap_or(usize::MAX)) {
        Ok(v) => v,
        Err(e) => return util::err_ret(prog, e, util::FAIL),
    };
    // The query returns newest-first; journal output is oldest-first unless -r is given.
    entries.reverse();
    if let Some(u) = &unit {
        let ul = u.to_ascii_lowercase();
        entries.retain(|e| {
            e.provider.to_ascii_lowercase().contains(&ul)
                || e.text.to_ascii_lowercase().contains(&ul)
        });
    }
    if reverse {
        entries.reverse();
    }
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into());
    for e in &entries {
        print_entry(e, &host);
    }
    if !follow {
        return util::OK;
    }

    // Follow: poll for records newer than the last one printed.
    let mut last = entries.iter().map(|e| e.record).max().unwrap_or(0);
    loop {
        sleep(Duration::from_secs(2));
        let cond = format!("EventRecordID>{}", last);
        let xp = if conds.is_empty() {
            format!("*[System[{}]]", cond)
        } else {
            format!("*[System[{} and {}]]", conds.join(" and "), cond)
        };
        let mut fresh = match query(&channel, &xp, false, 500) {
            Ok(v) => v,
            Err(e) => return util::err_ret(prog, e, util::FAIL),
        };
        fresh.sort_by_key(|e| e.record);
        for e in &fresh {
            if let Some(u) = &unit {
                let ul = u.to_ascii_lowercase();
                if !(e.provider.to_ascii_lowercase().contains(&ul)
                    || e.text.to_ascii_lowercase().contains(&ul))
                {
                    last = last.max(e.record);
                    continue;
                }
            }
            print_entry(e, &host);
            last = last.max(e.record);
        }
    }
}
