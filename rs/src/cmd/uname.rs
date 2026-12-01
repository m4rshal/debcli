//! uname: Windows NT identity. The kernel release is the real NT version (e.g. 10.0.26200),
//! never a Linux-style string. Kernel name is "Windows_NT" and OS is "Windows".

use crate::util;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO};

#[repr(C)]
#[allow(non_snake_case)]
struct RtlOsVersionInfoW {
    dwOSVersionInfoSize: u32,
    dwMajorVersion: u32,
    dwMinorVersion: u32,
    dwBuildNumber: u32,
    dwPlatformId: u32,
    szCSDVersion: [u16; 128],
}

const HELP: &str = "\
Usage: uname [-asnrvmo] [--all]
  -a  all   -s  kernel name (Windows_NT)   -n  network node (computer name)
  -r  kernel release (NT version)          -v  kernel version (build number)
  -m  machine (hardware architecture)      -o  operating system (Windows)";

/// (major, minor, build) from RtlGetVersion (not affected by application compatibility shims).
pub fn nt_version() -> (u32, u32, u32) {
    unsafe {
        let ntdll = GetModuleHandleW(crate::util::wide("ntdll.dll").as_ptr());
        if ntdll.is_null() {
            return (0, 0, 0);
        }
        let f = GetProcAddress(ntdll as HMODULE, c"RtlGetVersion".as_ptr().cast());
        match f {
            Some(func) => {
                let func: unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32 =
                    std::mem::transmute(func);
                let mut info: RtlOsVersionInfoW = std::mem::zeroed();
                info.dwOSVersionInfoSize = std::mem::size_of::<RtlOsVersionInfoW>() as u32;
                if func(&mut info) == 0 {
                    (info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
                } else {
                    (0, 0, 0)
                }
            }
            None => (0, 0, 0),
        }
    }
}

/// Native machine architecture (correct even when this binary runs under emulation).
pub fn machine() -> &'static str {
    let mut si: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetNativeSystemInfo(&mut si) };
    match unsafe { si.Anonymous.Anonymous.wProcessorArchitecture } {
        9 => "x86_64",   // PROCESSOR_ARCHITECTURE_AMD64
        12 => "aarch64", // PROCESSOR_ARCHITECTURE_ARM64
        0 => "i686",     // PROCESSOR_ARCHITECTURE_INTEL
        _ => "unknown",
    }
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into())
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let (mut s, mut n, mut r, mut v, mut m, mut o) = (false, false, false, false, false, false);
    let mut any = false;
    for a in args {
        if a == "--all" {
            s = true;
            n = true;
            r = true;
            v = true;
            m = true;
            o = true;
            any = true;
            continue;
        }
        match util::short_flags(a) {
            Some(fl) => {
                for f in fl {
                    any = true;
                    match f {
                        'a' => {
                            s = true;
                            n = true;
                            r = true;
                            v = true;
                            m = true;
                            o = true;
                        }
                        's' => s = true,
                        'n' => n = true,
                        'r' => r = true,
                        'v' => v = true,
                        'm' => m = true,
                        'o' => o = true,
                        other => {
                            return util::usage_err(prog, format!("unknown option '-{}'", other));
                        }
                    }
                }
            }
            None => return util::usage_err(prog, format!("unexpected argument '{}'", a)),
        }
    }
    if !any {
        s = true;
    }

    let (maj, min, build) = nt_version();
    let release = format!("{}.{}.{}", maj, min, build);
    let mut parts: Vec<String> = Vec::new();
    if s {
        parts.push("Windows_NT".into());
    }
    if n {
        parts.push(hostname());
    }
    if r {
        parts.push(release);
    }
    if v {
        parts.push(format!("#{}", build));
    }
    if m {
        parts.push(machine().into());
    }
    if o {
        parts.push("Windows".into());
    }
    println!("{}", parts.join(" "));
    util::OK
}
