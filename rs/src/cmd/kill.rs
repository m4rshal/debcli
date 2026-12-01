//! kill: send TERM or KILL (both forced termination on Windows) or check existence with 0.
//! Other signals (HUP, INT, USR1, ...) have no Windows equivalent and are refused explicitly.

use crate::procs;
use crate::util;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER};
use windows_sys::Win32::System::Threading::TerminateProcess;

const HELP: &str = "\
Usage: kill [-s SIGNAL | -SIGNAL] PID...
       kill -l
  Signals: TERM (15, default), KILL (9), 0 (check that the process exists).
  On Windows TERM and KILL both force termination (TerminateProcess); there is no
  graceful signal delivery. Other signals are not supported.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Signal {
    Zero,
    Term,
    Kill,
}

pub enum SendErr {
    Denied,
    Gone,
    Other(String),
}

pub fn parse_signal(s: &str) -> Option<Signal> {
    let t = s.trim().to_ascii_uppercase();
    let t = t.strip_prefix("SIG").unwrap_or(&t);
    match t {
        "0" => Some(Signal::Zero),
        "15" | "TERM" => Some(Signal::Term),
        "9" | "KILL" => Some(Signal::Kill),
        _ => None,
    }
}

pub fn send(pid: u32, sig: Signal) -> Result<(), SendErr> {
    match sig {
        Signal::Zero => match procs::open_for_terminate(pid) {
            Ok(_) => Ok(()),
            Err(code) => Err(map_err(code)),
        },
        Signal::Term | Signal::Kill => {
            let h = match procs::open_for_terminate(pid) {
                Ok(h) => h,
                Err(code) => return Err(map_err(code)),
            };
            if unsafe { TerminateProcess(h.raw(), 1) } == 0 {
                let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                return Err(map_err(code));
            }
            Ok(())
        }
    }
}

fn map_err(code: u32) -> SendErr {
    if code == ERROR_ACCESS_DENIED {
        SendErr::Denied
    } else if code == ERROR_INVALID_PARAMETER {
        SendErr::Gone
    } else {
        SendErr::Other(format!("error {}", code))
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    if args.first().map(String::as_str) == Some("-l") {
        println!("TERM KILL 0");
        return util::OK;
    }
    let mut sig = Signal::Term;
    let mut pids: Vec<&str> = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if a == "-s" {
            match it.next().and_then(|v| parse_signal(v)) {
                Some(s) => sig = s,
                None => return util::unsupported(prog, "signal", "Supported: TERM, KILL, 0"),
            }
        } else if let Some(rest) = a
            .strip_prefix('-')
            .filter(|r| !r.is_empty() && !r.starts_with('-'))
        {
            if rest.chars().all(|c| c.is_ascii_digit())
                || rest.chars().all(|c| c.is_ascii_alphabetic())
            {
                match parse_signal(rest) {
                    Some(s) => sig = s,
                    None => {
                        return util::unsupported(
                            prog,
                            &format!("signal {}", a),
                            "Supported: TERM, KILL, 0",
                        );
                    }
                }
            } else {
                return util::usage_err(prog, format!("invalid argument '{}'", a));
            }
        } else {
            pids.push(a);
        }
    }
    if pids.is_empty() {
        return util::usage_err(prog, "no process ID given");
    }
    let mut code = util::OK;
    for p in pids {
        let pid: u32 = match p.parse() {
            Ok(v) => v,
            Err(_) => {
                eprintln!("{}: invalid pid '{}'", prog, p);
                code = util::FAIL;
                continue;
            }
        };
        match send(pid, sig) {
            Ok(()) => {}
            Err(SendErr::Denied) => {
                eprintln!("{}: ({}) - Operation not permitted", prog, pid);
                code = util::FAIL;
            }
            Err(SendErr::Gone) => {
                eprintln!("{}: ({}) - No such process", prog, pid);
                code = util::FAIL;
            }
            Err(SendErr::Other(m)) => {
                eprintln!("{}: ({}) - {}", prog, pid, m);
                code = util::FAIL;
            }
        }
    }
    code
}
