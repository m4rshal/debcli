//! Network state from the Windows IP Helper API (iphlpapi), exposed as plain Rust data.
//! Shared by `ip`, `ifconfig` and `traceroute`.
//!
//! The unsafe helpers here read Win32 tables whose layout is defined by the IP Helper API;
//! each one documents the pointer contract it relies on.
#![allow(unsafe_op_in_unsafe_fn)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, GetIpInterfaceEntry, GetIpNetTable2,
    IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_IPNET_TABLE2,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_INET,
};

/// IF_TYPE_SOFTWARE_LOOPBACK
pub const IF_TYPE_LOOPBACK: u32 = 24;
/// IfOperStatusUp
pub const OPER_UP: i32 = 1;
/// NlpoDhcp (IP_ADAPTER_UNICAST_ADDRESS.PrefixOrigin)
const PREFIX_ORIGIN_DHCP: i32 = 3;
/// GAA_FLAG_INCLUDE_PREFIX
const GAA_FLAG_INCLUDE_PREFIX: u32 = 0x0010;
/// Lifetime value meaning "infinite" (same as Linux "forever").
pub const LIFETIME_INFINITE: u32 = u32::MAX;

#[derive(Clone)]
pub struct Addr {
    pub ip: IpAddr,
    pub prefix: u8,
    pub dhcp: bool,
    pub valid: u32,
    pub preferred: u32,
}

#[derive(Clone)]
pub struct Iface {
    pub index: u32,
    pub name: String,
    pub mac: Vec<u8>,
    pub mtu: u32,
    pub up: bool,
    pub loopback: bool,
    pub addrs: Vec<Addr>,
}

#[derive(Clone)]
pub struct Route {
    pub dest: IpAddr,
    pub prefix: u8,
    pub gateway: Option<IpAddr>,
    pub ifindex: u32,
    pub metric: u32,
    pub proto: u32,
}

#[derive(Clone)]
pub struct Neigh {
    pub ip: IpAddr,
    pub ifindex: u32,
    pub mac: Vec<u8>,
    pub state: u32,
}

/// Reads a NUL-terminated UTF-16 pointer into a String.
unsafe fn pwstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

/// Converts a SOCKADDR pointer to IpAddr for AF_INET / AF_INET6.
unsafe fn sockaddr_ip(sa: *const SOCKADDR) -> Option<IpAddr> {
    if sa.is_null() {
        return None;
    }
    match (*sa).sa_family {
        f if f == AF_INET => {
            let v4 = &*(sa as *const SOCKADDR_IN);
            Some(IpAddr::V4(Ipv4Addr::from(
                v4.sin_addr.S_un.S_addr.to_ne_bytes(),
            )))
        }
        f if f == AF_INET6 => {
            let v6 = &*(sa as *const SOCKADDR_IN6);
            Some(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.u.Byte)))
        }
        _ => None,
    }
}

/// Converts SOCKADDR_INET (route next hop, neighbour address) to IpAddr.
unsafe fn inet_ip(sa: &SOCKADDR_INET) -> Option<IpAddr> {
    sockaddr_ip(sa as *const SOCKADDR_INET as *const SOCKADDR)
}

/// Prefix mask bytes -> IPv4 broadcast address for `ip addr` output.
pub fn ipv4_broadcast(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let host_bits = 32u32.saturating_sub(prefix as u32);
    let mask: u32 = if host_bits >= 32 {
        0
    } else {
        u32::MAX << host_bits
    };
    let v = u32::from(ip) | !mask;
    Ipv4Addr::from(v)
}

pub fn interfaces() -> Result<Vec<Iface>, String> {
    let mut size: u32 = 15_000;
    let mut buf: Vec<u8>;
    loop {
        buf = vec![0u8; size as usize];
        let r = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                GAA_FLAG_INCLUDE_PREFIX,
                std::ptr::null(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            )
        };
        if r == ERROR_SUCCESS {
            break;
        }
        if r != ERROR_BUFFER_OVERFLOW {
            return Err(format!("GetAdaptersAddresses failed with error {}", r));
        }
    }

    let mut out = Vec::new();
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = unsafe { &*p };
        let index = unsafe { a.Anonymous1.Anonymous.IfIndex };
        let name = unsafe { pwstr(a.FriendlyName) };
        let mac = a.PhysicalAddress[..a.PhysicalAddressLength as usize].to_vec();
        let mut addrs = Vec::new();
        let mut u = a.FirstUnicastAddress;
        while !u.is_null() {
            let ua = unsafe { &*u };
            if let Some(ip) = unsafe { sockaddr_ip(ua.Address.lpSockaddr) } {
                addrs.push(Addr {
                    ip,
                    prefix: ua.OnLinkPrefixLength,
                    dhcp: ua.PrefixOrigin == PREFIX_ORIGIN_DHCP,
                    valid: ua.ValidLifetime,
                    preferred: ua.PreferredLifetime,
                });
            }
            u = ua.Next;
        }
        out.push(Iface {
            index,
            name,
            mac,
            mtu: a.Mtu,
            up: a.OperStatus == OPER_UP,
            loopback: a.IfType == IF_TYPE_LOOPBACK,
            addrs,
        });
        p = a.Next;
    }
    Ok(out)
}

pub fn routes() -> Result<Vec<Route>, String> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let r = unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) };
    if r != ERROR_SUCCESS || table.is_null() {
        return Err(format!("GetIpForwardTable2 failed with error {}", r));
    }
    let mut out = Vec::new();
    unsafe {
        let n = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), n);
        for row in rows {
            let dest = match inet_ip(&row.DestinationPrefix.Prefix) {
                Some(d) => d,
                None => continue,
            };
            out.push(Route {
                dest,
                prefix: row.DestinationPrefix.PrefixLength,
                gateway: inet_ip(&row.NextHop).filter(|g| !g.is_unspecified()),
                ifindex: row.InterfaceIndex,
                metric: row.Metric,
                proto: row.Protocol as u32,
            });
        }
        FreeMibTable(table as *const core::ffi::c_void);
    }
    Ok(out)
}

pub fn neighbors() -> Result<Vec<Neigh>, String> {
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    let r = unsafe { GetIpNetTable2(AF_UNSPEC, &mut table) };
    if r != ERROR_SUCCESS || table.is_null() {
        return Err(format!("GetIpNetTable2 failed with error {}", r));
    }
    let mut out = Vec::new();
    unsafe {
        let n = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), n);
        for row in rows {
            if let Some(ip) = inet_ip(&row.Address) {
                out.push(Neigh {
                    ip,
                    ifindex: row.InterfaceIndex,
                    mac: row.PhysicalAddress[..row.PhysicalAddressLength as usize].to_vec(),
                    state: row.State as u32,
                });
            }
        }
        FreeMibTable(table as *const core::ffi::c_void);
    }
    Ok(out)
}

/// Scope as `ip addr` prints it: host (loopback), link (link-local), global otherwise.
pub fn scope_of(ip: &IpAddr) -> &'static str {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            if o[0] == 127 {
                "host"
            } else if o[0] == 169 && o[1] == 254 {
                "link"
            } else {
                "global"
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                "host"
            } else if (v6.segments()[0] & 0xffc0) == 0xfe80 {
                "link"
            } else {
                "global"
            }
        }
    }
}

/// Interface metric as Windows reports it (MIB_IPINTERFACE_ROW), with the automatic flag.
#[derive(Clone, Copy, Debug)]
pub struct IfMetric {
    pub metric: u32,
    /// When true, the effective route metric is RouteMetric + InterfaceMetric.
    pub automatic: bool,
}

/// Reads the interface metric for one interface and address family (IPv4 or IPv6).
pub fn interface_metric(v4: bool, ifindex: u32) -> Option<IfMetric> {
    let mut row: MIB_IPINTERFACE_ROW = unsafe { std::mem::zeroed() };
    row.Family = if v4 { AF_INET } else { AF_INET6 };
    row.InterfaceIndex = ifindex;
    if unsafe { GetIpInterfaceEntry(&mut row) } != ERROR_SUCCESS {
        return None;
    }
    Some(IfMetric {
        metric: row.Metric,
        automatic: row.UseAutomaticMetric != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broadcast_for_common_prefixes() {
        assert_eq!(
            ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 10), 24),
            Ipv4Addr::new(192, 168, 1, 255)
        );
        assert_eq!(
            ipv4_broadcast(Ipv4Addr::new(10, 0, 0, 1), 8),
            Ipv4Addr::new(10, 255, 255, 255)
        );
        assert_eq!(
            ipv4_broadcast(Ipv4Addr::new(100, 64, 135, 125), 32),
            Ipv4Addr::new(100, 64, 135, 125)
        );
    }

    #[test]
    fn scope_follows_iproute2_rules() {
        assert_eq!(scope_of(&"127.0.0.1".parse().unwrap()), "host");
        assert_eq!(scope_of(&"169.254.1.2".parse().unwrap()), "link");
        assert_eq!(scope_of(&"10.1.2.3".parse().unwrap()), "global");
        assert_eq!(scope_of(&"fe80::1".parse().unwrap()), "link");
        assert_eq!(scope_of(&"::1".parse().unwrap()), "host");
        assert_eq!(scope_of(&"2001:db8::1".parse().unwrap()), "global");
    }
}
