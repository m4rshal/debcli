//! Process enumeration and per-process details (Windows API only).
//! Used by ss, ps, pgrep, pkill, kill and top.
//!
//! Details that need elevated or same-user access (command line, owner) are optional:
//! when Windows denies access they are None and the caller prints a fallback.

use crate::util::{self, Handle};
use std::collections::HashMap;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
};

pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
pub const PROCESS_VM_READ: u32 = 0x0010;
pub const PROCESS_TERMINATE: u32 = 0x0001;

#[derive(Clone)]
pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    /// Executable file name as stored by Windows, e.g. "svchost.exe".
    pub exe: String,
}

impl ProcEntry {
    /// Linux-style short name: executable name without the ".exe" suffix.
    pub fn short_name(&self) -> String {
        short_exe(&self.exe)
    }
}

pub fn short_exe(exe: &str) -> String {
    let n = exe.len();
    if n > 4 && exe[n - 4..].eq_ignore_ascii_case(".exe") {
        exe[..n - 4].to_string()
    } else {
        exe.to_string()
    }
}

/// Snapshot of every process (pid, parent, image name). Empty on failure.
pub fn snapshot() -> Vec<ProcEntry> {
    let mut out = Vec::new();
    unsafe {
        let h = match Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) {
            Some(h) => h,
            None => return out,
        };
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(h.raw(), &mut e) != 0 {
            loop {
                out.push(ProcEntry {
                    pid: e.th32ProcessID,
                    ppid: e.th32ParentProcessID,
                    exe: util::from_wide(&e.szExeFile),
                });
                if Process32NextW(h.raw(), &mut e) == 0 {
                    break;
                }
            }
        }
    }
    out
}

/// pid -> short process name, used to annotate socket owners.
pub fn name_map() -> HashMap<u32, String> {
    snapshot()
        .into_iter()
        .map(|p| (p.pid, p.short_name()))
        .collect()
}

/// Everything ps/top need about one process. Optional fields are None when access is denied.
#[derive(Clone, Default)]
pub struct Info {
    pub pid: u32,
    pub ppid: u32,
    pub exe: String,
    pub image: Option<String>,
    pub cmdline: Option<String>,
    pub user: Option<String>,
    pub session: Option<u32>,
    /// Total CPU time (kernel + user) in 100 ns units.
    pub cpu_100ns: Option<u64>,
    /// Process creation time as FILETIME (100 ns since 1601-01-01 UTC).
    pub creation: Option<u64>,
    pub rss_kb: Option<u64>,
    /// Commit charge (private bytes) in KiB; used as the VSZ equivalent.
    pub vsz_kb: Option<u64>,
}

impl Info {
    pub fn short_name(&self) -> String {
        short_exe(&self.exe)
    }
    /// Command for display: command line, else image path, else short name.
    pub fn command(&self) -> String {
        self.cmdline
            .clone()
            .or_else(|| self.image.clone())
            .unwrap_or_else(|| self.short_name())
    }
}

fn ft_to_u64(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

pub fn now_filetime() -> u64 {
    let mut f = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut f) };
    ft_to_u64(f)
}

/// Lifetime CPU percentage (100 = one full logical CPU), as `ps` reports it.
pub fn lifetime_cpu_percent(i: &Info, now: u64) -> f64 {
    match (i.cpu_100ns, i.creation) {
        (Some(cpu), Some(c)) if now > c => cpu as f64 * 100.0 / (now - c) as f64,
        _ => 0.0,
    }
}

/// Owner account name (no domain) for a process, via its access token.
fn owner(h: HANDLE) -> Option<String> {
    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(h, TOKEN_QUERY, &mut tok) == 0 {
            return None;
        }
        let tok = Handle::new(tok)?;
        let mut need: u32 = 0;
        GetTokenInformation(tok.raw(), TokenUser, std::ptr::null_mut(), 0, &mut need);
        if need == 0 {
            return None;
        }
        let mut buf = vec![0u8; need as usize];
        if GetTokenInformation(
            tok.raw(),
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            need,
            &mut need,
        ) == 0
        {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut name = [0u16; 256];
        let mut dom = [0u16; 256];
        let mut nlen = name.len() as u32;
        let mut dlen = dom.len() as u32;
        let mut use_: SID_NAME_USE = 0;
        if LookupAccountSidW(
            std::ptr::null(),
            tu.User.Sid,
            name.as_mut_ptr(),
            &mut nlen,
            dom.as_mut_ptr(),
            &mut dlen,
            &mut use_,
        ) == 0
        {
            return None;
        }
        Some(util::from_wide(&name))
    }
}

/// Command line via PEB -> RTL_USER_PROCESS_PARAMETERS (x64, same-bitness processes only).
fn command_line(pid: u32) -> Option<String> {
    type NtQueryInfo = unsafe extern "system" fn(HANDLE, i32, *mut c_void, u32, *mut u32) -> i32;
    #[repr(C)]
    struct ProcessBasicInformation {
        reserved1: *mut c_void,
        peb: *mut c_void,
        reserved2: [*mut c_void; 2],
        unique_pid: usize,
        reserved3: *mut c_void,
    }
    unsafe {
        let ntdll = GetModuleHandleW(util::wide("ntdll.dll").as_ptr());
        if ntdll.is_null() {
            return None;
        }
        let f = GetProcAddress(ntdll, c"NtQueryInformationProcess".as_ptr().cast())?;
        let nt: NtQueryInfo = std::mem::transmute(f);
        let h = Handle::new(OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
            0,
            pid,
        ))?;
        let mut pbi: ProcessBasicInformation = std::mem::zeroed();
        let mut ret = 0u32;
        if nt(
            h.raw(),
            0,
            &mut pbi as *mut _ as *mut c_void,
            std::mem::size_of::<ProcessBasicInformation>() as u32,
            &mut ret,
        ) != 0
        {
            return None;
        }
        if pbi.peb.is_null() {
            return None;
        }
        let read = |addr: usize, buf: &mut [u8]| -> bool {
            let mut n = 0usize;
            ReadProcessMemory(
                h.raw(),
                addr as *const c_void,
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                &mut n,
            ) != 0
                && n == buf.len()
        };
        let mut params_ptr = [0u8; 8];
        if !read(pbi.peb as usize + 0x20, &mut params_ptr) {
            return None;
        }
        let params = usize::from_le_bytes(params_ptr);
        // UNICODE_STRING CommandLine at +0x70: Length u16, MaxLength u16, Buffer ptr at +8
        let mut us = [0u8; 16];
        if !read(params + 0x70, &mut us) {
            return None;
        }
        let len = u16::from_le_bytes([us[0], us[1]]) as usize;
        let buf_ptr = usize::from_le_bytes(us[8..16].try_into().ok()?);
        if len == 0 || len > 65536 || buf_ptr == 0 {
            return Some(String::new());
        }
        let mut raw = vec![0u8; len];
        if !read(buf_ptr, &mut raw) {
            return None;
        }
        #[allow(clippy::chunks_exact_to_as_chunks)]
        let words: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&words))
    }
}

/// Full details for one process. Missing values stay None (access denied, exited, etc.).
pub fn details(e: &ProcEntry) -> Info {
    let mut info = Info {
        pid: e.pid,
        ppid: e.ppid,
        exe: e.exe.clone(),
        ..Default::default()
    };
    let mut session: u32 = 0;
    if unsafe { ProcessIdToSessionId(e.pid, &mut session) } != 0 {
        info.session = Some(session);
    }
    if e.pid == 0 || e.pid == 4 {
        // System Idle / System: no accessible details.
        return info;
    }
    let h = match Handle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.pid) }) {
        Some(h) => h,
        None => return info,
    };
    unsafe {
        let (mut c, mut x, mut k, mut u) = (
            std::mem::zeroed::<FILETIME>(),
            std::mem::zeroed::<FILETIME>(),
            std::mem::zeroed::<FILETIME>(),
            std::mem::zeroed::<FILETIME>(),
        );
        if GetProcessTimes(h.raw(), &mut c, &mut x, &mut k, &mut u) != 0 {
            info.creation = Some(ft_to_u64(c));
            info.cpu_100ns = Some(ft_to_u64(k) + ft_to_u64(u));
        }
        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessMemoryInfo(h.raw(), &mut pmc as *mut _ as *mut _, pmc.cb) != 0 {
            info.rss_kb = Some(pmc.WorkingSetSize as u64 / 1024);
            info.vsz_kb = Some(pmc.PrivateUsage as u64 / 1024);
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(h.raw(), 0, buf.as_mut_ptr(), &mut len) != 0 {
            info.image = Some(util::from_wide(&buf[..len as usize]));
        }
    }
    info.user = owner(h.raw());
    info.cmdline = command_line(e.pid);
    info
}

/// Snapshot + details for every process (or only `pids` when given).
pub fn gather(pids: Option<&[u32]>) -> Vec<Info> {
    snapshot()
        .iter()
        .filter(|e| pids.is_none_or(|p| p.contains(&e.pid)))
        .map(details)
        .collect()
}

/// Current process's session id (for "processes in my terminal session").
pub fn my_session() -> Option<u32> {
    let mut s = 0u32;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut s) } != 0 {
        Some(s)
    } else {
        None
    }
}

/// Opens a process for termination (used by kill / pkill).
pub fn open_for_terminate(pid: u32) -> Result<Handle, u32> {
    let h = unsafe {
        OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        Err(unsafe { windows_sys::Win32::Foundation::GetLastError() })
    } else {
        Ok(Handle(h))
    }
}

/// Current system-wide CPU times (idle, kernel, user) in 100 ns units.
pub fn system_times() -> Option<(u64, u64, u64)> {
    let (mut i, mut k, mut u) = unsafe {
        (
            std::mem::zeroed::<FILETIME>(),
            std::mem::zeroed::<FILETIME>(),
            std::mem::zeroed::<FILETIME>(),
        )
    };
    let ok =
        unsafe { windows_sys::Win32::System::Threading::GetSystemTimes(&mut i, &mut k, &mut u) };
    if ok == 0 {
        None
    } else {
        Some((ft_to_u64(i), ft_to_u64(k), ft_to_u64(u)))
    }
}

/// Creation time as local "HH:MM" (ps START / STIME column).
pub fn local_hhmm(ft: u64) -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    let utc = FILETIME {
        dwLowDateTime: (ft & 0xffff_ffff) as u32,
        dwHighDateTime: (ft >> 32) as u32,
    };
    let mut local: FILETIME = unsafe { std::mem::zeroed() };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToLocalFileTime(&utc, &mut local) == 0 {
            return "--:--".into();
        }
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&local, &mut st);
    }
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

/// Total physical memory in KiB.
pub fn total_phys_kb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return 0;
    }
    m.ullTotalPhys / 1024
}

/// "HH:MM:SS" cumulative CPU time.
pub fn cpu_time_text(cpu_100ns: u64) -> String {
    let secs = cpu_100ns / 10_000_000;
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Current local time as "HH:MM:SS".
pub fn local_hms(ft: u64) -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    let utc = FILETIME {
        dwLowDateTime: (ft & 0xffff_ffff) as u32,
        dwHighDateTime: (ft >> 32) as u32,
    };
    let mut local: FILETIME = unsafe { std::mem::zeroed() };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToLocalFileTime(&utc, &mut local) == 0 {
            return "--:--:--".into();
        }
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&local, &mut st);
    }
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}
