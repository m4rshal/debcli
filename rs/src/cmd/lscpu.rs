//! lscpu: CPU topology from GetLogicalProcessorInformationEx, cache sizes, and CPU identity
//! from the registry (HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0). Labels follow util-linux.

use crate::util;
use std::collections::BTreeMap;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW,
    RegOpenKeyExW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetNativeSystemInfo, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, GetNumaHighestNodeNumber};

const RELATION_ALL: i32 = 0xffff;
const RELATION_NUMA: u32 = 1;
const RELATION_CACHE: u32 = 2;
const RELATION_PROCESSOR_CORE: u32 = 0;
const RELATION_PROCESSOR_PACKAGE: u32 = 3;

const HELP: &str = "\
Usage: lscpu [-h]
  Shows CPU architecture, topology, cache sizes and model name.
  Windows does not expose NUMA node CPU lists or vulnerability status.";

fn reg_string(sub: &str, value: &str) -> Option<String> {
    let mut key: HKEY = std::ptr::null_mut();
    let subw = util::wide(sub);
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, subw.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let vw = util::wide(value);
        let mut len: u32 = 0;
        RegGetValueW(
            key,
            std::ptr::null(),
            vw.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut len,
        );
        if len == 0 {
            RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u16; (len as usize) / 2 + 1];
        let r = RegGetValueW(
            key,
            std::ptr::null(),
            vw.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
        );
        RegCloseKey(key);
        if r != 0 {
            None
        } else {
            Some(util::from_wide(&buf).trim().to_string())
        }
    }
}

fn reg_dword(sub: &str, value: &str) -> Option<u32> {
    let mut key: HKEY = std::ptr::null_mut();
    let subw = util::wide(sub);
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, subw.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let vw = util::wide(value);
        let mut v: u32 = 0;
        let mut len: u32 = 4;
        let r = RegGetValueW(
            key,
            std::ptr::null(),
            vw.as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_DWORD,
            std::ptr::null_mut(),
            &mut v as *mut u32 as *mut _,
            &mut len,
        );
        RegCloseKey(key);
        if r == 0 { Some(v) } else { None }
    }
}

/// Raw SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX records for RelationAll.
fn topology() -> Vec<u8> {
    let mut len: u32 = 0;
    unsafe { GetLogicalProcessorInformationEx(RELATION_ALL, std::ptr::null_mut(), &mut len) };
    if len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; len as usize];
    let ok = unsafe {
        GetLogicalProcessorInformationEx(RELATION_ALL, buf.as_mut_ptr() as *mut _, &mut len)
    };
    if ok == 0 {
        return Vec::new();
    }
    buf.truncate(len as usize);
    buf
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_ne_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Walks the variable-length records. Returns (cores, packages, caches: level+type -> bytes).
fn walk(buf: &[u8]) -> (u32, u32, BTreeMap<(u8, u32), u32>, u32) {
    let (mut cores, mut packages, mut numa) = (0u32, 0u32, 0u32);
    let mut caches: BTreeMap<(u8, u32), u32> = BTreeMap::new();
    let mut off = 0usize;
    while off + 8 <= buf.len() {
        let rel = rd_u32(buf, off);
        let size = rd_u32(buf, off + 4) as usize;
        if size == 0 || off + size > buf.len() {
            break;
        }
        match rel {
            RELATION_PROCESSOR_CORE => cores += 1,
            RELATION_PROCESSOR_PACKAGE => packages += 1,
            RELATION_NUMA => numa += 1,
            RELATION_CACHE => {
                let level = buf[off + 8];
                let size_bytes = rd_u32(buf, off + 12);
                let ctype = rd_u32(buf, off + 16);
                caches.insert((level, ctype), size_bytes);
            }
            _ => {}
        }
        off += size;
    }
    (cores, packages, caches, numa)
}

fn cache_label(level: u8, ctype: u32) -> String {
    match (level, ctype) {
        (1, 1) => "L1i cache".into(),
        (1, 2) => "L1d cache".into(),
        (l, _) => format!("L{} cache", l),
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    if let Some(bad) = args.first() {
        return util::usage_err(prog, format!("unknown option '{}'", bad));
    }

    let mut si: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetNativeSystemInfo(&mut si) };
    let arch = match unsafe { si.Anonymous.Anonymous.wProcessorArchitecture } {
        9 => "x86_64",
        12 => "aarch64",
        0 => "i686",
        _ => "unknown",
    };
    let logical = unsafe { GetActiveProcessorCount(0xffff) }; // ALL_PROCESSOR_GROUPS
    let (cores, packages, caches, _numa) = walk(&topology());
    let packages = packages.max(1);
    let cores_per_socket = if cores > 0 { cores / packages } else { 0 };
    let threads_per_core = logical.checked_div(cores).unwrap_or(0);
    let mut highest: u32 = 0;
    unsafe { GetNumaHighestNodeNumber(&mut highest) };
    let numa_nodes = highest + 1;

    let cpu_key = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
    let model = reg_string(cpu_key, "ProcessorNameString").unwrap_or_else(|| "unknown".into());
    let vendor = reg_string(cpu_key, "VendorIdentifier").unwrap_or_else(|| "unknown".into());
    let mhz = reg_dword(cpu_key, "~MHz");

    let mut rows: Vec<(String, String)> = Vec::new();
    rows.push(("Architecture".into(), arch.into()));
    rows.push(("CPU(s)".into(), logical.to_string()));
    rows.push((
        "On-line CPU(s) list".into(),
        if logical > 0 {
            format!("0-{}", logical - 1)
        } else {
            String::new()
        },
    ));
    rows.push(("Vendor ID".into(), vendor));
    rows.push(("Model name".into(), model));
    rows.push(("Thread(s) per core".into(), threads_per_core.to_string()));
    rows.push(("Core(s) per socket".into(), cores_per_socket.to_string()));
    rows.push(("Socket(s)".into(), packages.to_string()));
    rows.push(("NUMA node(s)".into(), numa_nodes.to_string()));
    if let Some(m) = mhz {
        rows.push(("CPU max MHz".into(), m.to_string()));
    }
    for ((level, ctype), bytes) in &caches {
        rows.push((cache_label(*level, *ctype), format!("{} KiB", bytes / 1024)));
    }

    let w = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0) + 2;
    for (k, v) in rows {
        println!("{:<w$}{}", format!("{}:", k), v, w = w);
    }
    util::OK
}
