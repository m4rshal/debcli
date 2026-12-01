//! Command registry. Each entry: (name, entry point, one-line summary).

pub mod apt;
pub mod extended;
pub mod free;
pub mod ifconfig;
pub mod ip;
pub mod journalctl;
pub mod kill;
pub mod lsblk;
pub mod lscpu;
pub mod pgrep;
pub mod ps;
pub mod ss;
pub mod systemctl;
pub mod top;
pub mod traceroute;
pub mod uname;

use crate::util;

pub type Entry = fn(&str, &[String]) -> i32;

pub const COMMANDS: &[(&str, Entry, &str)] = &[
    (
        "ip",
        ip::run,
        "show / manipulate network interfaces, routes, neighbours (read-only subset)",
    ),
    (
        "ss",
        ss::run,
        "socket statistics (TCP/UDP) with owning process",
    ),
    (
        "ifconfig",
        ifconfig::run,
        "list network interfaces (net-tools style)",
    ),
    (
        "traceroute",
        traceroute::run,
        "print the route packets take to a host (IPv4 ICMP)",
    ),
    ("uname", uname::run, "print system information"),
    ("free", free::run, "display memory usage"),
    ("lscpu", lscpu::run, "display CPU architecture information"),
    ("lsblk", lsblk::run, "list volumes (drive letters)"),
    ("ps", ps::run, "report process status"),
    (
        "pgrep",
        pgrep::run_pgrep,
        "look up processes by name or command line",
    ),
    (
        "pkill",
        pgrep::run_pkill,
        "signal processes by name or command line",
    ),
    (
        "kill",
        kill::run,
        "send a signal to processes (TERM/KILL only)",
    ),
    ("top", top::run, "process monitor (batch mode only)"),
    (
        "systemctl",
        systemctl::run,
        "control Windows services (systemd-style verbs)",
    ),
    (
        "journalctl",
        journalctl::run,
        "read the Windows Event Log (systemd-style options)",
    ),
    (
        "apt",
        apt::run,
        "package manager wrapper over winget and scoop",
    ),
    (
        "chmod",
        extended::run_chmod,
        "change read-only attribute (u+w / u-w only)",
    ),
    ("chown", extended::run_chown, "not supported on Windows"),
    ("mount", extended::run_mount, "not supported on Windows"),
    ("umount", extended::run_umount, "not supported on Windows"),
    ("locate", extended::run_locate, "not supported on Windows"),
    (
        "htop",
        extended::run_htop,
        "not supported on Windows (use: top -b -n 1)",
    ),
];

pub fn dispatch(name: &str, args: &[String]) -> i32 {
    match COMMANDS.iter().find(|(n, _, _)| *n == name) {
        Some((_, f, _)) => f(name, args),
        None => {
            if name.is_empty() {
                util::err("debcli", "no command given");
            } else {
                util::err("debcli", format!("unknown command '{}'", name));
            }
            util::USAGE
        }
    }
}
