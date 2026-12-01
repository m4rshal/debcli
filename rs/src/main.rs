//! debcli: BusyBox-style multicall binary.
//! The command is chosen by the executable name (argv[0], e.g. ip.exe) or, when the
//! executable is named debcli.exe, by the first argument (e.g. `debcli ip addr`).

mod cmd;
mod mem;
mod net;
mod procs;
mod storage;
mod util;

use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    // A closed pipe (e.g. `ps | head`) ends the program quietly, as on Linux, instead of panicking.
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .map(|s| s.as_str())
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("");
        if msg.contains("failed printing to") {
            std::process::exit(util::OK);
        }
        eprintln!("debcli: internal error: {}", info);
        std::process::exit(util::FAIL);
    }));
    std::process::exit(run());
}

fn run() -> i32 {
    let argv: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let argv0 = argv.first().map(|s| stem_lower(s)).unwrap_or_default();

    if argv0 == "debcli" {
        match argv.get(1).map(String::as_str) {
            None | Some("-h") | Some("--help") => {
                print_help();
                util::OK
            }
            Some("-V") | Some("--version") => {
                println!("debcli {}", VERSION);
                util::OK
            }
            Some("list") => {
                for (name, _, _) in cmd::COMMANDS {
                    println!("{}", name);
                }
                util::OK
            }
            Some(name) => cmd::dispatch(&name.to_ascii_lowercase(), &argv[2..]),
        }
    } else {
        cmd::dispatch(&argv0, &argv[1..])
    }
}

/// "C:\bin\IP.EXE" -> "ip"
fn stem_lower(s: &str) -> String {
    Path::new(s)
        .file_stem()
        .map(|f| f.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn print_help() {
    println!(
        "debcli {} - Linux-compatible CLI commands for Windows",
        VERSION
    );
    println!();
    println!("Usage: debcli COMMAND [ARGS...]   or run a command name directly (ip, ss, ...)");
    println!("       debcli list                 list all commands");
    println!();
    for (name, _, summary) in cmd::COMMANDS {
        println!("  {:<12} {}", name, summary);
    }
}
