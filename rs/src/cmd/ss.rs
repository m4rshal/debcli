//! ss: TCP/UDP socket listing from the IP Helper owner-PID tables (includes owning process).
//! Linux-compatible columns. Values Windows does not provide are printed as `-`, never as a
//! measured 0: Recv-Q and Send-Q (not exposed by the table API) and fd (no per-process fd numbers).
//! Addresses are always numeric (no service-name lookup), so -n is accepted and implied.
//! Column widths are computed from the content (F01); nothing is truncated.

use crate::procs;
use crate::util;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

const HELP: &str = "\
Usage: ss [ OPTIONS ]
  -t       TCP sockets          -u    UDP sockets
  -l       listening sockets    -a    all sockets (listening and connected)
  -n       numeric (always on)  -p    show owning process
  -4 / -6  IPv4 / IPv6 only     -H    suppress header
Recv-Q/Send-Q and fd are shown as '-' (Windows does not expose them).
IPv6 addresses with a scope are shown as [addr%SCOPE]:port, where SCOPE is the interface index.";

#[derive(Clone)]
struct Sock {
    tcp: bool,
    local: (IpAddr, u16, u32),
    peer: (IpAddr, u16, u32),
    state: String,
    pid: u32,
}

const TCP_STATES: [&str; 13] = [
    "",
    "CLOSE",
    "LISTEN",
    "SYN-SENT",
    "SYN-RECV",
    "ESTAB",
    "FIN-WAIT-1",
    "FIN-WAIT-2",
    "CLOSE-WAIT",
    "CLOSING",
    "LAST-ACK",
    "TIME-WAIT",
    "CLOSE",
];

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_ne_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn port_of(raw: u32) -> u16 {
    u16::from_be((raw & 0xffff) as u16)
}

/// Fetches an owner-PID table (TCP or UDP) for one address family, retrying on size change.
fn fetch(tcp: bool, family: u32) -> Option<Vec<u8>> {
    let mut size: u32 = 0;
    loop {
        let mut buf = vec![0u8; size as usize];
        let ptr = if buf.is_empty() {
            std::ptr::null_mut()
        } else {
            buf.as_mut_ptr() as *mut core::ffi::c_void
        };
        let r = unsafe {
            if tcp {
                GetExtendedTcpTable(ptr, &mut size, 0, family, TCP_TABLE_OWNER_PID_ALL, 0)
            } else {
                GetExtendedUdpTable(ptr, &mut size, 0, family, UDP_TABLE_OWNER_PID, 0)
            }
        };
        if r == NO_ERROR {
            buf.truncate(size as usize);
            return Some(buf);
        }
        if r != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
    }
}

/// Parses one owner-PID table. Layouts (x64, little-endian):
///   MIB_TCPROW_OWNER_PID  (24): state, local addr, local port, remote addr, remote port, pid
///   MIB_TCP6ROW_OWNER_PID (56): local[16], local scope, local port, remote[16], remote scope,
///                               remote port, state, pid
///   MIB_UDPROW_OWNER_PID  (12): local addr, local port, pid
///   MIB_UDP6ROW_OWNER_PID (28): local[16], local scope, local port, pid
fn collect(tcp: bool, family: u32, out: &mut Vec<Sock>) {
    let buf = match fetch(tcp, family) {
        Some(b) => b,
        None => return,
    };
    if buf.len() < 4 {
        return;
    }
    let n = rd_u32(&buf, 0) as usize;
    let v6 = family == AF_INET6 as u32;
    let row = match (tcp, v6) {
        (true, false) => 24,
        (true, true) => 56,
        (false, false) => 12,
        (false, true) => 28,
    };
    let v6addr = |r: &[u8], off: usize| -> IpAddr {
        let mut a = [0u8; 16];
        a.copy_from_slice(&r[off..off + 16]);
        IpAddr::V6(Ipv6Addr::from(a))
    };
    for i in 0..n {
        let off = 4 + i * row;
        if off + row > buf.len() {
            break;
        }
        let r = &buf[off..off + row];
        let (local, peer, state, pid) = match (tcp, v6) {
            (true, false) => {
                let la = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 4).to_ne_bytes()));
                let ra = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 12).to_ne_bytes()));
                (
                    (la, port_of(rd_u32(r, 8)), 0),
                    (ra, port_of(rd_u32(r, 16)), 0),
                    rd_u32(r, 0),
                    rd_u32(r, 20),
                )
            }
            (true, true) => (
                (v6addr(r, 0), port_of(rd_u32(r, 20)), rd_u32(r, 16)),
                (v6addr(r, 24), port_of(rd_u32(r, 44)), rd_u32(r, 40)),
                rd_u32(r, 48),
                rd_u32(r, 52),
            ),
            (false, false) => {
                let la = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 0).to_ne_bytes()));
                (
                    (la, port_of(rd_u32(r, 4)), 0),
                    (IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0, 0),
                    0,
                    rd_u32(r, 8),
                )
            }
            (false, true) => (
                (v6addr(r, 0), port_of(rd_u32(r, 20)), rd_u32(r, 16)),
                (IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0, 0),
                0,
                rd_u32(r, 24),
            ),
        };
        let state_name = if tcp {
            TCP_STATES
                .get(state as usize)
                .copied()
                .unwrap_or("UNKNOWN")
                .to_string()
        } else {
            "UNCONN".to_string()
        };
        out.push(Sock {
            tcp,
            local,
            peer,
            state: state_name,
            pid,
        });
    }
}

/// `addr:port`, `[addr]:port`, or `[addr%scope]:port` for IPv6 with a scope. A port of 0 is
/// printed as `*` (wildcard), as ss does.
fn fmt_addr(ip: &IpAddr, port: u16, scope: u32) -> String {
    let p = if port == 0 {
        "*".to_string()
    } else {
        port.to_string()
    };
    match ip {
        IpAddr::V4(v4) => format!("{}:{}", v4, p),
        IpAddr::V6(v6) => {
            if scope != 0 {
                format!("[{}%{}]:{}", v6, scope, p)
            } else {
                format!("[{}]:{}", v6, p)
            }
        }
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let (mut want_t, mut want_u, mut listen, mut all, mut procs_on, mut v4, mut v6, mut header) =
        (false, false, false, false, false, false, false, true);
    for a in args {
        if let Some(flags) = util::short_flags(a) {
            for f in flags {
                match f {
                    't' => want_t = true,
                    'u' => want_u = true,
                    'l' => listen = true,
                    'a' => all = true,
                    'p' => procs_on = true,
                    'n' => {}
                    '4' => v4 = true,
                    '6' => v6 = true,
                    'H' => header = false,
                    other => return util::usage_err(prog, format!("unknown option '-{}'", other)),
                }
            }
        } else {
            return util::usage_err(prog, format!("unexpected argument '{}'", a));
        }
    }
    if !want_t && !want_u {
        want_t = true;
        want_u = true;
    }

    let mut socks: Vec<Sock> = Vec::new();
    let families: Vec<u32> = match (v4, v6) {
        (true, false) => vec![AF_INET as u32],
        (false, true) => vec![AF_INET6 as u32],
        _ => vec![AF_INET as u32, AF_INET6 as u32],
    };
    for fam in &families {
        if want_t {
            collect(true, *fam, &mut socks);
        }
        if want_u {
            collect(false, *fam, &mut socks);
        }
    }

    // Selection: -l listening only; -a everything; default = connected (non-listening) TCP + all UDP.
    socks.retain(|s| {
        if listen {
            !s.tcp || s.state == "LISTEN"
        } else if all {
            true
        } else {
            !s.tcp || s.state != "LISTEN"
        }
    });
    socks.sort_by_key(|a| (!a.tcp, a.local.1));

    let names: HashMap<u32, String> = if procs_on {
        procs::name_map()
    } else {
        HashMap::new()
    };

    let mut headers = vec![
        "Netid",
        "State",
        "Recv-Q",
        "Send-Q",
        "Local Address:Port",
        "Peer Address:Port",
    ];
    if procs_on {
        headers.push("Process");
    }
    let rows: Vec<Vec<String>> = socks
        .iter()
        .map(|s| {
            let mut row = vec![
                if s.tcp { "tcp" } else { "udp" }.to_string(),
                s.state.clone(),
                "-".to_string(), // Recv-Q: not exposed by Windows (not a measured 0)
                "-".to_string(), // Send-Q: not exposed by Windows
                fmt_addr(&s.local.0, s.local.1, s.local.2),
                fmt_addr(&s.peer.0, s.peer.1, s.peer.2),
            ];
            if procs_on {
                let name = names
                    .get(&s.pid)
                    .cloned()
                    .unwrap_or_else(|| "?".to_string());
                // fd is '-': Windows has no per-process socket descriptor numbers
                row.push(format!("users:((\"{}\",pid={},fd=-))", name, s.pid));
            }
            row
        })
        .collect();
    let right = [false, false, true, true, false, false, false];
    let text = util::render_table(&headers, &rows, &right);
    if header {
        print!("{}", text);
    } else {
        // skip the header line but keep the same column widths
        let skip = text.find('\n').map_or(0, |i| i + 1);
        print!("{}", &text[skip..]);
    }
    util::OK
}
