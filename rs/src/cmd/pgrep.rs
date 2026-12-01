//! pgrep / pkill: select processes by name (default) or full command line (-f).
//! Patterns are regular expressions (like procps). pkill terminates the selected
//! processes. Windows has no catchable signals, so every pkill/kill "TERM" is a forced
//! termination (TerminateProcess); see COMPATIBILITY.md.

use crate::cmd::kill::{self, Signal};
use crate::procs::{self, Info, ProcEntry};
use crate::util;
use regex::RegexBuilder;

const PGREP_HELP: &str = "\
Usage: pgrep [-filnoxv] [-u USER] PATTERN
  -f  match against the full command line (default: process name)
  -i  ignore case      -x  exact match      -v  invert match
  -l  list PID and name    -n  newest only    -o  oldest only
  -u  owner account name";

const PKILL_HELP: &str = "\
Usage: pkill [-SIGNAL] [-fixnov] [-u USER] PATTERN
  Signals: TERM (default), KILL. Other signals are not supported on Windows.
  Same selection options as pgrep.";

pub struct Opts {
    pub full: bool,
    pub icase: bool,
    pub exact: bool,
    pub invert: bool,
    pub list: bool,
    pub newest: bool,
    pub oldest: bool,
    pub user: Option<String>,
    pub signal: Signal,
    pub pattern: String,
}

fn parse(prog: &str, args: &[String], killer: bool) -> Result<Opts, i32> {
    let mut o = Opts {
        full: false,
        icase: false,
        exact: false,
        invert: false,
        list: false,
        newest: false,
        oldest: false,
        user: None,
        signal: Signal::Term,
        pattern: String::new(),
    };
    let mut it = args.iter().peekable();
    let mut pattern: Option<String> = None;
    while let Some(a) = it.next() {
        if a == "-u" || a == "--uid" {
            match it.next() {
                Some(v) => o.user = Some(v.clone()),
                None => return Err(util::usage_err(prog, "option -u needs a user name")),
            }
            continue;
        }
        if killer
            && a.starts_with('-')
            && a.len() > 1
            && a[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
            && pattern.is_none()
        {
            match kill::parse_signal(&a[1..]) {
                Some(s) => o.signal = s,
                None => {
                    return Err(util::unsupported(
                        prog,
                        &format!("signal {}", a),
                        "Supported: TERM, KILL",
                    ));
                }
            }
            continue;
        }
        if let Some(fl) = util::short_flags(a) {
            if a.starts_with("--") {
                return Err(util::usage_err(prog, format!("unknown option '{}'", a)));
            }
            for f in fl {
                match f {
                    'f' => o.full = true,
                    'i' => o.icase = true,
                    'x' => o.exact = true,
                    'v' => o.invert = true,
                    'l' => o.list = true,
                    'n' => o.newest = true,
                    'o' => o.oldest = true,
                    other => {
                        return Err(util::usage_err(
                            prog,
                            format!("unknown option '-{}'", other),
                        ));
                    }
                }
            }
            continue;
        }
        if pattern.is_none() {
            pattern = Some(a.clone());
        } else {
            return Err(util::usage_err(
                prog,
                format!("unexpected argument '{}'", a),
            ));
        }
    }
    o.pattern = match pattern {
        Some(p) => p,
        None => return Err(util::usage_err(prog, "no pattern given")),
    };
    Ok(o)
}

/// Returns the processes matching the options, excluding this process.
pub fn select(prog: &str, o: &Opts) -> Result<Vec<Info>, i32> {
    let re_src = if o.exact {
        format!("^(?:{})$", o.pattern)
    } else {
        o.pattern.clone()
    };
    let re = match RegexBuilder::new(&re_src).case_insensitive(o.icase).build() {
        Ok(r) => r,
        Err(e) => {
            return Err(util::err_ret(
                prog,
                format!("invalid pattern: {}", e),
                util::USAGE,
            ));
        }
    };
    let me = std::process::id();
    let mut procs_all: Vec<Info> = if o.full || o.user.is_some() || o.newest || o.oldest {
        procs::gather(None)
    } else {
        procs::snapshot()
            .iter()
            .map(|e: &ProcEntry| Info {
                pid: e.pid,
                ppid: e.ppid,
                exe: e.exe.clone(),
                ..Default::default()
            })
            .collect()
    };
    procs_all.retain(|p| p.pid != me && p.pid != 0);
    let mut hits: Vec<Info> = procs_all
        .into_iter()
        .filter(|p| {
            let text = if o.full { p.command() } else { p.short_name() };
            let m = re.is_match(&text);
            let owner_ok = o.user.as_ref().is_none_or(|u| {
                p.user
                    .as_deref()
                    .is_some_and(|pu| pu.eq_ignore_ascii_case(u))
            });
            (m != o.invert) && owner_ok
        })
        .collect();
    if o.newest || o.oldest {
        hits.sort_by_key(|p| p.creation.unwrap_or(0));
        if o.newest {
            hits = hits.split_off(hits.len().saturating_sub(1));
        } else {
            hits.truncate(1);
        }
    } else {
        hits.sort_by_key(|p| p.pid);
    }
    Ok(hits)
}

pub fn run_pgrep(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", PGREP_HELP);
        return util::OK;
    }
    let o = match parse(prog, args, false) {
        Ok(o) => o,
        Err(c) => return c,
    };
    match select(prog, &o) {
        Ok(hits) if hits.is_empty() => util::FAIL,
        Ok(hits) => {
            for p in &hits {
                if o.list {
                    println!("{} {}", p.pid, p.short_name());
                } else {
                    println!("{}", p.pid);
                }
            }
            util::OK
        }
        Err(c) => c,
    }
}

pub fn run_pkill(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", PKILL_HELP);
        return util::OK;
    }
    let o = match parse(prog, args, true) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let hits = match select(prog, &o) {
        Ok(h) => h,
        Err(c) => return c,
    };
    if hits.is_empty() {
        return util::FAIL;
    }
    let mut code = util::OK;
    let mut any_killed = false;
    for p in &hits {
        match kill::send(p.pid, o.signal) {
            Ok(()) => any_killed = true,
            Err(kill::SendErr::Denied) => {
                eprintln!("{}: ({}) - Operation not permitted", prog, p.pid);
                code = util::DENIED;
            }
            Err(kill::SendErr::Gone) => {}
            Err(kill::SendErr::Other(m)) => {
                eprintln!("{}: ({}) - {}", prog, p.pid, m);
                code = util::FAIL;
            }
        }
    }
    if code == util::OK && !any_killed {
        return util::FAIL;
    }
    code
}
