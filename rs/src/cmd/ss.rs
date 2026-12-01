//! ss: TCP/UDP socket listing from the IP Helper owner-PID tables (includes owning process).
//! Linux-compatible columns. Differences: Recv-Q/Send-Q are always 0 (not exposed by
//! Windows), fd is shown as "-" (Windows has no per-process fd numbers), and names are
//! always numeric (no service-name lookup), so -n is accepted and implied.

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
Recv-Q/Send-Q are 0 and fd is '-' (not exposed by Windows).";

#[derive(Clone)]
struct Sock {
    tcp: bool,
    local: (IpAddr, u16),
    peer: (IpAddr, u16),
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
    // Row sizes: TCP4 24, TCP6 56, UDP4 12, UDP6 28 bytes.
    let row = match (tcp, v6) {
        (true, false) => 24,
        (true, true) => 56,
        (false, false) => 12,
        (false, true) => 28,
    };
    for i in 0..n {
        let off = 4 + i * row;
        if off + row > buf.len() {
            break;
        }
        let r = &buf[off..off + row];
        let (local, peer, state, pid) = if tcp && !v6 {
            let la = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 4).to_ne_bytes()));
            let ra = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 12).to_ne_bytes()));
            (
                (la, port_of(rd_u32(r, 8))),
                (ra, port_of(rd_u32(r, 16))),
                rd_u32(r, 0),
                rd_u32(r, 20),
            )
        } else if tcp && v6 {
            let mut la = [0u8; 16];
            la.copy_from_slice(&r[0..16]);
            let mut ra = [0u8; 16];
            // MIB_TCP6ROW_OWNER_PID: addr[16] scope port | addr[16] scope port | state pid
            ra.copy_from_slice(&r[24..40]);
            (
                (IpAddr::V6(Ipv6Addr::from(la)), port_of(rd_u32(r, 20))),
                (IpAddr::V6(Ipv6Addr::from(ra)), port_of(rd_u32(r, 44))),
                rd_u32(r, 48),
                rd_u32(r, 52),
            )
        } else if !v6 {
            let la = IpAddr::V4(Ipv4Addr::from(rd_u32(r, 0).to_ne_bytes()));
            let wild = (IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
            ((la, port_of(rd_u32(r, 4))), wild, 0, rd_u32(r, 8))
        } else {
            let mut la = [0u8; 16];
            la.copy_from_slice(&r[0..16]);
            let wild = (IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0);
            (
                (IpAddr::V6(Ipv6Addr::from(la)), port_of(rd_u32(r, 20))),
                wild,
                0,
                rd_u32(r, 24),
            )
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

fn fmt_addr(ip: &IpAddr, port: u16) -> String {
    let star = port == 0;
    match ip {
        IpAddr::V4(v4) => {
            if star {
                format!("{}:*", v4)
            } else {
                format!("{}:{}", v4, port)
            }
        }
        IpAddr::V6(v6) => {
            if star {
                format!("[{}]:*", v6)
            } else {
                format!("[{}]:{}", v6, port)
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

    if header {
        println!(
            "{:<6}{:<12}{:>7}{:>8}  {:<26}{:<26}{}",
            "Netid",
            "State",
            "Recv-Q",
            "Send-Q",
            "Local Address:Port",
            "Peer Address:Port",
            if procs_on { "Process" } else { "" }
        );
    }
    for s in &socks {
        let netid = if s.tcp { "tcp" } else { "udp" };
        let mut line = format!(
            "{:<6}{:<12}{:>7}{:>8}  {:<26}{:<26}",
            netid,
            s.state,
            0,
            0,
            fmt_addr(&s.local.0, s.local.1),
            fmt_addr(&s.peer.0, s.peer.1)
        );
        if procs_on {
            let name = names
                .get(&s.pid)
                .cloned()
                .unwrap_or_else(|| "?".to_string());
            line += &format!("users:((\"{}\",pid={},fd=-))", name, s.pid);
        }
        println!("{}", line.trim_end());
    }
    util::OK
}
