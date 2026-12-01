//! ip: read-only subset of iproute2 (addr, link, route, neigh) backed by IP Helper.
//! Output follows iproute2 layout. Fields Windows does not provide (qdisc, qlen, group,
//! per-interface routing table ids) are omitted rather than invented.

use crate::net::{self, Iface, LIFETIME_INFINITE};
use crate::util;
use std::net::IpAddr;

const HELP: &str = "\
Usage: ip [ -4 | -6 ] [ -br ] OBJECT { COMMAND | help }
  OBJECT: address|addr|a  link|l  route|r  neigh|neighbour|n
  COMMAND: show (default), list; optional 'dev NAME' filter
  -4 / -6      restrict to IPv4 / IPv6
  -br          brief one-line-per-interface output
Mutating commands (add, del, set, up, down, ...) are not supported on Windows;
use Set-NetIPAddress / New-NetRoute or netsh instead.";

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Any,
    V4,
    V6,
}

fn fam_ok(f: Family, ip: &IpAddr) -> bool {
    match f {
        Family::Any => true,
        Family::V4 => ip.is_ipv4(),
        Family::V6 => ip.is_ipv6(),
    }
}

fn lifetime(v: u32) -> String {
    if v == LIFETIME_INFINITE {
        "forever".into()
    } else {
        format!("{}sec", v)
    }
}

fn state_name(i: &Iface) -> &'static str {
    if i.loopback {
        "UNKNOWN"
    } else if i.up {
        "UP"
    } else {
        "DOWN"
    }
}

fn mac_text(m: &[u8]) -> String {
    m.iter()
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }

    let mut fam = Family::Any;
    let mut brief = false;
    let mut rest: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "-4" => fam = Family::V4,
            "-6" => fam = Family::V6,
            "-br" | "-brief" => brief = true,
            "-o" | "-oneline" | "-j" | "-json" | "-s" | "-stats" | "-d" | "-details" => {
                return util::unsupported(prog, &format!("option {}", a), "use the default output");
            }
            s if s.starts_with('-') => {
                return util::usage_err(prog, format!("unknown option '{}'", s));
            }
            s => rest.push(s),
        }
    }

    let object = match rest.first() {
        Some(o) => *o,
        None => {
            println!("{}", HELP);
            return util::USAGE;
        }
    };
    let mut verb = rest.get(1).copied().unwrap_or("show");
    let mut dev: Option<&str> = None;
    if verb == "dev" {
        dev = rest.get(2).copied();
        verb = "show";
    } else if rest.get(2).copied() == Some("dev") {
        dev = rest.get(3).copied();
    }

    match verb {
        "show" | "list" | "lst" | "ls" => {}
        "add" | "del" | "delete" | "change" | "chg" | "set" | "replace" | "flush" | "up"
        | "down" | "append" => {
            return util::unsupported(
                prog,
                &format!("ip {} {}", object, verb),
                "Use Set-NetIPAddress, New-NetRoute or netsh interface.",
            );
        }
        other => return util::usage_err(prog, format!("unknown command '{}'", other)),
    }

    let ifaces = match net::interfaces() {
        Ok(v) => v,
        Err(e) => return util::err_ret(prog, e, util::FAIL),
    };
    let dev_ok = |name: &str| dev.is_none_or(|d| d.eq_ignore_ascii_case(name));

    match object {
        "a" | "addr" | "address" => show_addr(&ifaces, fam, brief, &dev_ok),
        "l" | "link" => show_link(&ifaces, brief, &dev_ok),
        "r" | "route" | "ro" => show_route(&ifaces, fam, &dev_ok),
        "n" | "neigh" | "neighbour" | "neighbor" => show_neigh(&ifaces, fam, &dev_ok),
        other => util::usage_err(prog, format!("Object \"{}\" is unknown", other)),
    }
}

fn show_addr(ifaces: &[Iface], fam: Family, brief: bool, dev_ok: &dyn Fn(&str) -> bool) -> i32 {
    for i in ifaces.iter().filter(|i| dev_ok(&i.name)) {
        let addrs: Vec<_> = i.addrs.iter().filter(|a| fam_ok(fam, &a.ip)).collect();
        if fam != Family::Any && addrs.is_empty() {
            continue;
        }
        if brief {
            let list: Vec<String> = addrs
                .iter()
                .map(|a| format!("{}/{}", a.ip, a.prefix))
                .collect();
            println!("{:<16} {:<14} {}", i.name, state_name(i), list.join(" "));
            continue;
        }
        println!(
            "{}: {}: <{}> mtu {} state {}",
            i.index,
            i.name,
            flags(i),
            i.mtu,
            state_name(i)
        );
        print_link_mac(i);
        for a in addrs {
            let label = if a.ip.is_ipv4() { "inet" } else { "inet6" };
            let mut line = format!("    {} {}/{}", label, a.ip, a.prefix);
            if let IpAddr::V4(v4) = a.ip
                && !i.loopback
            {
                line += &format!(" brd {}", net::ipv4_broadcast(v4, a.prefix));
            }
            line += &format!(" scope {}", net::scope_of(&a.ip));
            if a.dhcp {
                line += " dynamic";
            }
            if a.ip.is_ipv4() {
                line += &format!(" {}", i.name);
            }
            println!("{}", line);
            println!(
                "       valid_lft {} preferred_lft {}",
                lifetime(a.valid),
                lifetime(a.preferred)
            );
        }
    }
    util::OK
}

fn show_link(ifaces: &[Iface], brief: bool, dev_ok: &dyn Fn(&str) -> bool) -> i32 {
    for i in ifaces.iter().filter(|i| dev_ok(&i.name)) {
        if brief {
            let mac = if i.mac.is_empty() {
                "<none>".to_string()
            } else {
                mac_text(&i.mac)
            };
            println!("{:<16} {:<14} {}", i.name, state_name(i), mac);
            continue;
        }
        println!(
            "{}: {}: <{}> mtu {} state {}",
            i.index,
            i.name,
            flags(i),
            i.mtu,
            state_name(i)
        );
        print_link_mac(i);
    }
    util::OK
}

fn flags(i: &Iface) -> String {
    let mut f: Vec<&str> = Vec::new();
    if i.loopback {
        f.push("LOOPBACK");
    } else {
        f.push("BROADCAST");
        f.push("MULTICAST");
    }
    if i.up {
        f.push("UP");
        f.push("LOWER_UP");
    }
    f.join(",")
}

fn print_link_mac(i: &Iface) {
    if i.mac.is_empty() {
        return;
    }
    if i.loopback {
        println!(
            "    link/loopback {} brd {}",
            mac_text(&i.mac),
            mac_text(&i.mac)
        );
    } else {
        println!("    link/ether {} brd ff:ff:ff:ff:ff:ff", mac_text(&i.mac));
    }
}

/// Windows routing protocol number -> iproute2 "proto" label.
fn proto_name(p: u32) -> String {
    match p {
        2 => "kernel".into(),
        3 => "static".into(),
        other => format!("windows-{}", other),
    }
}

fn show_route(ifaces: &[Iface], fam: Family, dev_ok: &dyn Fn(&str) -> bool) -> i32 {
    let routes = match net::routes() {
        Ok(r) => r,
        Err(e) => return util::err_ret("ip", e, util::FAIL),
    };
    let name_of = |idx: u32| {
        ifaces
            .iter()
            .find(|i| i.index == idx)
            .map(|i| i.name.clone())
            .unwrap_or_else(|| idx.to_string())
    };
    let mut rows: Vec<_> = routes
        .iter()
        .filter(|r| fam_ok(fam, &r.dest) && dev_ok(&name_of(r.ifindex)))
        .collect();
    // default routes first, then by prefix length (longest first) like `ip route`
    rows.sort_by_key(|r| (r.prefix != 0, std::cmp::Reverse(r.prefix)));
    for r in rows {
        let dev = name_of(r.ifindex);
        let mut line = if r.prefix == 0 && r.dest.is_unspecified() {
            "default".to_string()
        } else {
            format!("{}/{}", r.dest, r.prefix)
        };
        if let Some(gw) = r.gateway {
            line += &format!(" via {}", gw);
        }
        line += &format!(" dev {} proto {}", dev, proto_name(r.proto));
        if r.gateway.is_none() && r.prefix != 0 {
            line += " scope link";
            if let Some(src) = connected_src(ifaces, r.ifindex, &r.dest) {
                line += &format!(" src {}", src);
            }
        }
        line += &format!(" metric {}", r.metric);
        println!("{}", line);
    }
    util::OK
}

/// Address on `ifindex` that belongs to the same network as `dest` (for `src` field).
fn connected_src(ifaces: &[Iface], ifindex: u32, dest: &IpAddr) -> Option<IpAddr> {
    let i = ifaces.iter().find(|i| i.index == ifindex)?;
    i.addrs
        .iter()
        .find(|a| same_family(&a.ip, dest) && same_net(&a.ip, a.prefix, dest))
        .map(|a| a.ip)
}

fn same_family(a: &IpAddr, b: &IpAddr) -> bool {
    a.is_ipv4() == b.is_ipv4()
}

fn same_net(a: &IpAddr, prefix: u8, b: &IpAddr) -> bool {
    match (a, b) {
        (IpAddr::V4(x), IpAddr::V4(y)) => {
            let bits = 32u32.saturating_sub(prefix as u32);
            let mask = if bits >= 32 { 0 } else { u32::MAX << bits };
            (u32::from(*x) & mask) == (u32::from(*y) & mask)
        }
        (IpAddr::V6(x), IpAddr::V6(y)) => {
            let bits = 128u32.saturating_sub(prefix as u32);
            let mask: u128 = if bits >= 128 { 0 } else { u128::MAX << bits };
            (u128::from(*x) & mask) == (u128::from(*y) & mask)
        }
        _ => false,
    }
}

fn neigh_state(s: u32) -> &'static str {
    match s {
        0 => "FAILED",
        1 => "INCOMPLETE",
        2 => "PROBE",
        3 => "DELAY",
        4 => "STALE",
        5 => "REACHABLE",
        6 => "PERMANENT",
        _ => "NONE",
    }
}

fn show_neigh(ifaces: &[Iface], fam: Family, dev_ok: &dyn Fn(&str) -> bool) -> i32 {
    let neighs = match net::neighbors() {
        Ok(n) => n,
        Err(e) => return util::err_ret("ip", e, util::FAIL),
    };
    for n in neighs.iter().filter(|n| fam_ok(fam, &n.ip)) {
        let dev = ifaces
            .iter()
            .find(|i| i.index == n.ifindex)
            .map(|i| i.name.clone())
            .unwrap_or_else(|| n.ifindex.to_string());
        if !dev_ok(&dev) {
            continue;
        }
        let lladdr = if n.mac.is_empty() {
            String::new()
        } else {
            format!(" lladdr {}", mac_text(&n.mac))
        };
        println!("{} dev {}{} {}", n.ip, dev, lladdr, neigh_state(n.state));
    }
    util::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_network_checks_prefix() {
        let a: IpAddr = "10.11.204.83".parse().unwrap();
        assert!(same_net(&a, 16, &"10.11.0.0".parse().unwrap()));
        assert!(!same_net(&a, 24, &"10.11.0.0".parse().unwrap()));
        assert!(!same_net(&a, 16, &"fe80::1".parse().unwrap()));
    }

    #[test]
    fn neighbour_states_map_to_iproute2_names() {
        assert_eq!(neigh_state(5), "REACHABLE");
        assert_eq!(neigh_state(6), "PERMANENT");
        assert_eq!(neigh_state(99), "NONE");
    }
}
