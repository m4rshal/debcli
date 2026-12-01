//! systemctl: systemd-style verbs over the Windows Service Control Manager.
//! Unit = Windows service short name (the key, not the display name); ".service" is optional.
//! Mapping: running->active running, stopped->inactive dead (failed if exit code != 0),
//! start_pending->activating start, stop_pending->deactivating stop, paused->"paused".
//! Start type: auto/boot/system -> enabled, demand -> manual, disabled -> disabled.
//! start/stop/restart/enable/disable need an elevated process (exit code 4 otherwise).

use crate::util;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_MORE_DATA, ERROR_SERVICE_ALREADY_RUNNING,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, GetLastError,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, ENUM_SERVICE_STATUS_PROCESSW,
    EnumServicesStatusExW, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW,
    QueryServiceConfigW, QueryServiceStatusEx, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SC_STATUS_PROCESS_INFO, SERVICE_AUTO_START, SERVICE_CONTROL_STOP,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_NO_CHANGE, SERVICE_STATE_ALL, SERVICE_STATUS,
    SERVICE_STATUS_PROCESS, StartServiceW,
};

const HELP: &str = "\
Usage: systemctl [OPTIONS] COMMAND [UNIT...]
Commands:
  list-units [--all]        list loaded (running) services; --all lists every service
  list-unit-files           list services with their start type (enabled/manual/disabled)
  status UNIT               show service state and PID
  is-active UNIT            print active/inactive/failed/...  (exit 0 when active)
  is-enabled UNIT           print enabled/manual/disabled    (exit 0 when enabled)
  start|stop|restart UNIT   control a service (administrator)
  enable|disable UNIT       change start type (administrator)
  daemon-reload             no-op on Windows (accepted for compatibility)
Options: --no-pager, --no-legend, -a/--all, --type=service (accepted), -q
Only Windows services are managed; systemd targets, timers and sockets do not exist here.";

const SERVICE_BOOT_START: u32 = 0;
const SERVICE_SYSTEM_START: u32 = 1;
const SERVICE_WIN32_MASK: u32 = 0x30;

struct Svc {
    name: String,
    display: String,
    state: u32,
    exit_code: u32,
}

fn state_text(s: u32, exit_code: u32) -> (&'static str, &'static str) {
    match s {
        4 => ("active", "running"),
        1 => {
            if exit_code != 0 {
                ("failed", "failed")
            } else {
                ("inactive", "dead")
            }
        }
        2 => ("activating", "start"),
        3 => ("deactivating", "stop"),
        5 => ("activating", "continue"),
        6 => ("deactivating", "pause"),
        7 => ("active", "paused"),
        _ => ("unknown", "unknown"),
    }
}

fn wide_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0usize;
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        util::from_wide(std::slice::from_raw_parts(p, n + 1))
    }
}

struct Scm(SC_HANDLE);
impl Drop for Scm {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

struct Svch(SC_HANDLE);
impl Drop for Svch {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn open_scm(access: u32) -> Result<Scm, String> {
    let h = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), access) };
    if h.is_null() {
        Err(util::last_error())
    } else {
        Ok(Scm(h))
    }
}

fn list_services() -> Result<Vec<Svc>, String> {
    let scm = open_scm(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut out = Vec::new();
    let mut resume: u32 = 0;
    let mut buf: Vec<u8> = vec![0; 256 * 1024];
    loop {
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        let ok = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32_MASK,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut needed,
                &mut returned,
                &mut resume,
                std::ptr::null(),
            )
        };
        let err = if ok == 0 {
            unsafe { GetLastError() }
        } else {
            0
        };
        let entries = unsafe {
            std::slice::from_raw_parts(
                buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                returned as usize,
            )
        };
        for e in entries {
            out.push(Svc {
                name: wide_to_string(e.lpServiceName),
                display: wide_to_string(e.lpDisplayName),
                state: e.ServiceStatusProcess.dwCurrentState,
                exit_code: e.ServiceStatusProcess.dwWin32ExitCode,
            });
        }
        if ok != 0 {
            break;
        }
        if err != ERROR_MORE_DATA {
            return Err(format!(
                "EnumServicesStatusEx failed: {}",
                util::last_error()
            ));
        }
        buf.resize(needed as usize, 0);
    }
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    Ok(out)
}

/// Opens a service by unit name (with or without ".service").
fn open_svc(name: &str, access: u32) -> Result<Svch, String> {
    let short = name.strip_suffix(".service").unwrap_or(name);
    let scm = open_scm(SC_MANAGER_CONNECT)?;
    let w = util::wide(short);
    let h = unsafe { OpenServiceW(scm.0, w.as_ptr(), access) };
    if h.is_null() {
        let code = unsafe { GetLastError() };
        if code == ERROR_SERVICE_DOES_NOT_EXIST {
            return Err(format!("NOT_FOUND:{}", short));
        }
        if code == ERROR_ACCESS_DENIED {
            return Err("DENIED".into());
        }
        return Err(format!("OpenService failed: {}", util::last_error()));
    }
    Ok(Svch(h))
}

fn query_status(h: &Svch) -> Option<SERVICE_STATUS_PROCESS> {
    let mut st: SERVICE_STATUS_PROCESS = unsafe { std::mem::zeroed() };
    let mut need: u32 = 0;
    let ok = unsafe {
        QueryServiceStatusEx(
            h.0,
            SC_STATUS_PROCESS_INFO,
            &mut st as *mut _ as *mut u8,
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut need,
        )
    };
    if ok == 0 { None } else { Some(st) }
}

fn start_type(h: &Svch) -> Option<u32> {
    let mut need: u32 = 0;
    unsafe { QueryServiceConfigW(h.0, std::ptr::null_mut(), 0, &mut need) };
    if need == 0 {
        return None;
    }
    let mut buf = vec![0u8; need as usize];
    if unsafe {
        QueryServiceConfigW(
            h.0,
            buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW,
            need,
            &mut need,
        )
    } == 0
    {
        return None;
    }
    let cfg = unsafe { &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW) };
    Some(cfg.dwStartType)
}

fn enabled_text(st: u32) -> &'static str {
    match st {
        SERVICE_BOOT_START | SERVICE_SYSTEM_START | SERVICE_AUTO_START => "enabled",
        SERVICE_DEMAND_START => "manual",
        SERVICE_DISABLED => "disabled",
        _ => "unknown",
    }
}

fn not_found(prog: &str, unit: &str) -> i32 {
    eprintln!("{}: Unit {}.service could not be found.", prog, unit);
    4
}

fn denied(prog: &str, verb: &str, unit: &str) -> i32 {
    eprintln!(
        "{}: Failed to {} {}.service: Access denied (run as administrator)",
        prog, verb, unit
    );
    util::DENIED
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let mut all = false;
    let mut quiet = false;
    let mut legend = true;
    let mut positional: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "-a" | "--all" => all = true,
            "-q" | "--quiet" => quiet = true,
            "--no-pager" | "--type=service" | "--no-ask-password" => {}
            "--no-legend" => legend = false,
            s if s.starts_with('-') => {
                return util::usage_err(prog, format!("unknown option '{}'", s));
            }
            s => positional.push(s),
        }
    }
    let verb = match positional.first() {
        Some(v) => *v,
        None => {
            println!("{}", HELP);
            return util::USAGE;
        }
    };
    let units = &positional[1..];

    match verb {
        "list-unit-files" => list_unit_files(legend),
        "list-units" => list_units(all, legend),
        "status" => {
            if units.is_empty() {
                return list_units(false, legend);
            }
            status(prog, units[0], quiet)
        }
        "is-active" => is_active(prog, units, quiet),
        "is-enabled" => is_enabled(prog, units, quiet),
        "start" | "stop" | "restart" => control(prog, verb, units),
        "enable" | "disable" => set_start_type(prog, verb, units),
        "daemon-reload" => util::OK,
        other => util::usage_err(prog, format!("unknown command '{}'", other)),
    }
}

fn list_units(all: bool, legend: bool) -> i32 {
    let svcs = match list_services() {
        Ok(s) => s,
        Err(e) => return util::err_ret("systemctl", e, util::FAIL),
    };
    let rows: Vec<&Svc> = svcs
        .iter()
        .filter(|s| all || s.state == 4 || s.state == 2 || s.state == 3)
        .collect();
    println!(
        "{:<40} {:<6} {:<8} {:<10} DESCRIPTION",
        "UNIT", "LOAD", "ACTIVE", "SUB"
    );
    for s in &rows {
        let (active, sub) = state_text(s.state, s.exit_code);
        println!(
            "{:<40} {:<6} {:<8} {:<10} {}",
            format!("{}.service", s.name),
            "loaded",
            active,
            sub,
            s.display
        );
    }
    if legend {
        println!();
        println!("{} loaded units listed.", rows.len());
    }
    util::OK
}

fn list_unit_files(legend: bool) -> i32 {
    let svcs = match list_services() {
        Ok(s) => s,
        Err(e) => return util::err_ret("systemctl", e, util::FAIL),
    };
    println!("{:<40} {:<10} PRESET", "UNIT FILE", "STATE");
    let mut n = 0;
    for s in &svcs {
        let st = match open_svc(&s.name, 0x0001) {
            Ok(h) => start_type(&h),
            Err(_) => None,
        };
        let state = st.map(enabled_text).unwrap_or("unknown");
        println!("{:<40} {:<10} -", format!("{}.service", s.name), state);
        n += 1;
    }
    if legend {
        println!();
        println!("{} unit files listed.", n);
    }
    util::OK
}

fn status(prog: &str, unit: &str, quiet: bool) -> i32 {
    let h = match open_svc(unit, 0x0001 | 0x0004) {
        Ok(h) => h,
        Err(e) if e.starts_with("NOT_FOUND") => {
            return not_found(prog, unit.trim_end_matches(".service"));
        }
        Err(e) => return util::err_ret(prog, e, util::FAIL),
    };
    let st = match query_status(&h) {
        Some(s) => s,
        None => return util::err_ret(prog, "QueryServiceStatusEx failed", util::FAIL),
    };
    let short = unit.trim_end_matches(".service");
    let display = list_services()
        .ok()
        .and_then(|v| v.into_iter().find(|s| s.name.eq_ignore_ascii_case(short)))
        .map(|s| s.display)
        .unwrap_or_default();
    let (active, sub) = state_text(st.dwCurrentState, st.dwWin32ExitCode);
    let enabled = start_type(&h).map(enabled_text).unwrap_or("unknown");
    let dot = util::paint(
        util::color_enabled(),
        if active == "active" { "32" } else { "31" },
        "●",
    );
    if !quiet {
        println!("{} {}.service - {}", dot, short, display);
        println!("     Loaded: loaded (SCM; start type {})", enabled);
        println!("     Active: {} ({})", active, sub);
        if st.dwProcessId != 0 {
            println!("   Main PID: {}", st.dwProcessId);
        }
    }
    if active == "active" { util::OK } else { 3 }
}

fn is_active(prog: &str, units: &[&str], quiet: bool) -> i32 {
    let unit = match units.first() {
        Some(u) => *u,
        None => return util::usage_err(prog, "missing unit name"),
    };
    let h = match open_svc(unit, 0x0004) {
        Ok(h) => h,
        Err(_) => {
            if !quiet {
                println!("inactive");
            }
            return 3;
        }
    };
    let st = match query_status(&h) {
        Some(s) => s,
        None => return util::FAIL,
    };
    let (active, _) = state_text(st.dwCurrentState, st.dwWin32ExitCode);
    if !quiet {
        println!("{}", active);
    }
    if active == "active" { util::OK } else { 3 }
}

fn is_enabled(prog: &str, units: &[&str], quiet: bool) -> i32 {
    let unit = match units.first() {
        Some(u) => *u,
        None => return util::usage_err(prog, "missing unit name"),
    };
    let h = match open_svc(unit, 0x0001) {
        Ok(h) => h,
        Err(_) => {
            if !quiet {
                println!("not-found");
            }
            return 1;
        }
    };
    let text = start_type(&h).map(enabled_text).unwrap_or("unknown");
    if !quiet {
        println!("{}", text);
    }
    if text == "enabled" { util::OK } else { 1 }
}

fn control(prog: &str, verb: &str, units: &[&str]) -> i32 {
    if units.is_empty() {
        return util::usage_err(prog, format!("{} needs a unit name", verb));
    }
    let mut code = util::OK;
    for unit in units {
        let short = unit.trim_end_matches(".service");
        let access = 0x0010 | 0x0020 | 0x0004 | 0x0001; // STOP | START | QUERY_STATUS | QUERY_CONFIG
        let h = match open_svc(unit, access) {
            Ok(h) => h,
            Err(e) if e == "DENIED" => {
                code = denied(prog, verb, short);
                continue;
            }
            Err(e) if e.starts_with("NOT_FOUND") => {
                code = not_found(prog, short);
                continue;
            }
            Err(e) => {
                code = util::err_ret(prog, e, util::FAIL);
                continue;
            }
        };
        let r = match verb {
            "start" => start(&h),
            "stop" => stop(&h),
            _ => stop(&h).and_then(|_| start(&h)),
        };
        match r {
            Ok(()) => {}
            Err(0) => {}
            Err(code_err) if code_err == ERROR_ACCESS_DENIED => code = denied(prog, verb, short),
            Err(code_err) => {
                eprintln!(
                    "{}: Failed to {} {}.service: error {}",
                    prog, verb, short, code_err
                );
                code = util::FAIL;
            }
        }
    }
    code
}

/// Ok on success; Err(code) with the Win32 error otherwise (0 = already in target state).
fn start(h: &Svch) -> Result<(), u32> {
    if unsafe { StartServiceW(h.0, 0, std::ptr::null()) } != 0 {
        return wait_state(h, 4);
    }
    let e = unsafe { GetLastError() };
    if e == ERROR_SERVICE_ALREADY_RUNNING {
        Err(0)
    } else {
        Err(e)
    }
}

fn stop(h: &Svch) -> Result<(), u32> {
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { ControlService(h.0, SERVICE_CONTROL_STOP, &mut st) } != 0 {
        return wait_state(h, 1);
    }
    let e = unsafe { GetLastError() };
    if e == ERROR_SERVICE_NOT_ACTIVE {
        Err(0)
    } else {
        Err(e)
    }
}

/// Polls until the service reaches `want` (4 running, 1 stopped) or 30 seconds pass.
fn wait_state(h: &Svch, want: u32) -> Result<(), u32> {
    let start = std::time::Instant::now();
    loop {
        match query_status(h) {
            Some(s) if s.dwCurrentState == want => return Ok(()),
            Some(_) => {}
            None => return Err(unsafe { GetLastError() }),
        }
        if start.elapsed() > std::time::Duration::from_secs(30) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

fn set_start_type(prog: &str, verb: &str, units: &[&str]) -> i32 {
    if units.is_empty() {
        return util::usage_err(prog, format!("{} needs a unit name", verb));
    }
    let target = if verb == "enable" {
        SERVICE_AUTO_START
    } else {
        SERVICE_DISABLED
    };
    let mut code = util::OK;
    for unit in units {
        let short = unit.trim_end_matches(".service");
        let h = match open_svc(unit, 0x0002) {
            Ok(h) => h,
            Err(e) if e == "DENIED" => {
                code = denied(prog, verb, short);
                continue;
            }
            Err(e) if e.starts_with("NOT_FOUND") => {
                code = not_found(prog, short);
                continue;
            }
            Err(e) => {
                code = util::err_ret(prog, e, util::FAIL);
                continue;
            }
        };
        let ok = unsafe {
            ChangeServiceConfigW(
                h.0,
                SERVICE_NO_CHANGE,
                target,
                SERVICE_NO_CHANGE,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            if e == ERROR_ACCESS_DENIED {
                code = denied(prog, verb, short);
            } else {
                code = util::err_ret(
                    prog,
                    format!("ChangeServiceConfig failed: error {}", e),
                    util::FAIL,
                );
            }
        }
    }
    code
}
