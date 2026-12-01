//! traceroute: hop discovery with ICMP echo requests and increasing TTL (IcmpSendEcho).
//! IPv4 only (IcmpSendEcho). Reverse DNS is not performed, so hops are printed as addresses.
//! Round-trip times are whole milliseconds because Windows reports them that way.

use crate::util;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IP_OPTION_INFORMATION, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

const IP_SUCCESS: u32 = 0;
const IP_TTL_EXPIRED_TRANSIT: u32 = 11013;
const PAYLOAD: usize = 32;

const HELP: &str = "\
Usage: traceroute [-m MAX_TTL] [-q PROBES] [-w TIMEOUT_SEC] [-n] HOST
  -m  maximum hops (default 30)     -q  probes per hop (default 3)
  -w  wait per probe in seconds (default 5)
  -n  accepted (reverse DNS is never performed)
IPv4 only. Payload is 32 bytes.";

struct Probe {
    addr: Option<Ipv4Addr>,
    rtt_ms: u32,
    reached: bool,
}

fn resolve(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        };
    }
    (host, 0)
        .to_socket_addrs()
        .ok()?
        .find_map(|a| match a.ip() {
            IpAddr::V4(v4) => Some(v4),
            _ => None,
        })
}

fn send(icmp: HANDLE, dest: Ipv4Addr, ttl: u8, timeout_ms: u32) -> Probe {
    let payload = [0x61u8; PAYLOAD];
    let opts = IP_OPTION_INFORMATION {
        Ttl: ttl,
        Tos: 0,
        Flags: 0,
        OptionsSize: 0,
        OptionsData: std::ptr::null_mut(),
    };
    // Reply buffer: ICMP_ECHO_REPLY header + payload + 8 bytes of ICMP error data.
    let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + PAYLOAD + 8 + 64];
    let n = unsafe {
        IcmpSendEcho(
            icmp,
            u32::from_ne_bytes(dest.octets()),
            payload.as_ptr() as *const core::ffi::c_void,
            PAYLOAD as u16,
            &opts,
            reply.as_mut_ptr() as *mut core::ffi::c_void,
            reply.len() as u32,
            timeout_ms,
        )
    };
    if n == 0 {
        return Probe {
            addr: None,
            rtt_ms: 0,
            reached: false,
        };
    }
    let rep = unsafe { &*(reply.as_ptr() as *const ICMP_ECHO_REPLY) };
    match rep.Status {
        IP_SUCCESS => Probe {
            addr: Some(Ipv4Addr::from(rep.Address.to_ne_bytes())),
            rtt_ms: rep.RoundTripTime,
            reached: true,
        },
        IP_TTL_EXPIRED_TRANSIT => Probe {
            addr: Some(Ipv4Addr::from(rep.Address.to_ne_bytes())),
            rtt_ms: rep.RoundTripTime,
            reached: false,
        },
        _ => Probe {
            addr: None,
            rtt_ms: 0,
            reached: false,
        },
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let (mut max_ttl, mut probes, mut wait_s) = (30u32, 3u32, 5u32);
    let mut host: Option<&str> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-n" => {}
            "-m" | "-q" | "-w" => {
                let v = match it.next().and_then(|v| v.parse::<u32>().ok()) {
                    Some(v) if v > 0 => v,
                    _ => return util::usage_err(prog, format!("invalid value for {}", a)),
                };
                match a.as_str() {
                    "-m" => max_ttl = v.min(255),
                    "-q" => probes = v.min(10),
                    _ => wait_s = v,
                }
            }
            s if s.starts_with('-') => {
                return util::usage_err(prog, format!("unknown option '{}'", s));
            }
            s => host = Some(s),
        }
    }
    let host = match host {
        Some(h) => h,
        None => return util::usage_err(prog, "missing HOST"),
    };
    let dest = match resolve(host) {
        Some(d) => d,
        None => {
            return util::err_ret(
                prog,
                format!(
                    "{}: Name or service not known (IPv4 address required)",
                    host
                ),
                util::FAIL,
            );
        }
    };

    let icmp = unsafe { IcmpCreateFile() };
    if icmp == INVALID_HANDLE_VALUE {
        return util::err_ret(
            prog,
            format!("IcmpCreateFile failed: {}", util::last_error()),
            util::FAIL,
        );
    }
    println!(
        "traceroute to {} ({}), {} hops max, {} byte payload",
        host, dest, max_ttl, PAYLOAD
    );
    let timeout_ms = wait_s.saturating_mul(1000);

    for ttl in 1..=max_ttl {
        let mut line = format!("{:>2} ", ttl);
        let mut reached = false;
        let mut shown_addr: Option<Ipv4Addr> = None;
        for _ in 0..probes {
            let p = send(icmp, dest, ttl as u8, timeout_ms);
            match p.addr {
                Some(a) => {
                    if shown_addr != Some(a) {
                        line += &format!(" {}", a);
                        shown_addr = Some(a);
                    }
                    line += &format!("  {} ms", p.rtt_ms);
                }
                None => line += "  *",
            }
            reached |= p.reached;
        }
        println!("{}", line);
        if reached {
            break;
        }
    }
    unsafe {
        IcmpCloseHandle(icmp);
    }
    util::OK
}
