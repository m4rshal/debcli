//! ifconfig (net-tools layout). Addresses, MAC, MTU and flags come from IP Helper.
//! Not provided: RX/TX packet counters and per-interface errors (not printed).

use crate::net::{self, Iface};
use crate::util;
use std::net::IpAddr;

const HELP: &str = "\
Usage: ifconfig [-a] [INTERFACE]
  Lists network interfaces (IPv4/IPv6 addresses, ether address, MTU, flags).
  Packet counters are not shown on Windows.";

/// net-tools flag word: UP=0x1 BROADCAST=0x2 LOOPBACK=0x8 RUNNING=0x40 MULTICAST=0x1000
fn flag_word(i: &Iface) -> (u32, String) {
    let mut bits = 0u32;
    let mut names: Vec<&str> = Vec::new();
    if i.up {
        bits |= 0x1;
        names.push("UP");
    }
    if i.loopback {
        bits |= 0x8;
        names.push("LOOPBACK");
    } else {
        bits |= 0x2;
        names.push("BROADCAST");
    }
    if i.up {
        bits |= 0x40;
        names.push("RUNNING");
    }
    if !i.loopback {
        bits |= 0x1000;
        names.push("MULTICAST");
    }
    (bits, names.join(","))
}

fn netmask_v4(prefix: u8) -> String {
    let p = prefix.min(32) as u32;
    let mask = if p == 0 { 0 } else { u32::MAX << (32 - p) };
    std::net::Ipv4Addr::from(mask).to_string()
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let mut want: Option<&str> = None;
    for a in args {
        match a.as_str() {
            "-a" | "-v" => {}
            s if s.starts_with('-') => {
                return util::usage_err(prog, format!("unknown option '{}'", s));
            }
            s => want = Some(s),
        }
    }
    let ifaces = match net::interfaces() {
        Ok(v) => v,
        Err(e) => return util::err_ret(prog, e, util::FAIL),
    };
    let mut shown = 0;
    for i in &ifaces {
        if let Some(w) = want
            && !i.name.eq_ignore_ascii_case(w)
        {
            continue;
        }
        shown += 1;
        let (bits, names) = flag_word(i);
        println!("{}: flags={}<{}>  mtu {}", i.name, bits, names, i.mtu);
        for a in &i.addrs {
            match a.ip {
                IpAddr::V4(v4) => {
                    let mut line = format!("        inet {}  netmask {}", v4, netmask_v4(a.prefix));
                    if !i.loopback {
                        line += &format!("  broadcast {}", net::ipv4_broadcast(v4, a.prefix));
                    }
                    println!("{}", line);
                }
                IpAddr::V6(v6) => {
                    let scope = match net::scope_of(&a.ip) {
                        "link" => "0x20<link>",
                        "host" => "0x10<host>",
                        _ => "0x0<global>",
                    };
                    println!(
                        "        inet6 {}  prefixlen {}  scopeid {}",
                        v6, a.prefix, scope
                    );
                }
            }
        }
        if !i.mac.is_empty() {
            let mac = i
                .mac
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<_>>()
                .join(":");
            println!("        ether {}  txqueuelen 0  (Ethernet)", mac);
        }
        println!();
    }
    if let Some(w) = want
        && shown == 0
    {
        return util::err_ret(
            prog,
            format!(
                "{}: error fetching interface information: Device not found",
                w
            ),
            util::FAIL,
        );
    }
    util::OK
}
