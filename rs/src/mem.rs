//! Memory readings shared by `free` and `top` (F08). Every value comes from a Windows API and
//! is either measured or absent; nothing is derived from the commit charge.
//!
//! Sources:
//!   - GlobalMemoryStatusEx: total physical memory and available physical memory.
//!   - GetPerformanceInfo: commit charge and limit, system cache ("Cache Bytes"), page size.
//!   - NtQuerySystemInformation(SystemPagefileInformation): per page file total and in-use
//!     pages. This is the real page-file usage (verified against Win32_PageFileUsage).
//!
//! Not available without administrator rights (reported as absent, never as 0): the standby
//! and free page lists, so Windows' strict "free" memory is not printed.

use std::ffi::c_void;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// SystemPagefileInformation (information class 18).
const SYSTEM_PAGEFILE_INFORMATION: u32 = 18;

#[derive(Clone, Debug)]
pub struct PageFile {
    pub name: String,
    pub total: u64,
    pub used: u64,
    pub peak: u64,
}

#[derive(Clone, Debug)]
pub struct Memory {
    /// Installed RAM usable by the OS.
    pub total_phys: u64,
    /// Available physical memory (Windows "Available", = free + standby + zeroed lists).
    pub avail_phys: u64,
    /// System cache (Windows "Cache Bytes"). Includes standby pages.
    pub cache: u64,
    pub commit_total: u64,
    pub commit_limit: u64,

    pub pagefiles: Vec<PageFile>,
}

impl Memory {
    pub fn used_phys(&self) -> u64 {
        self.total_phys.saturating_sub(self.avail_phys)
    }
    pub fn swap_total(&self) -> u64 {
        self.pagefiles.iter().map(|p| p.total).sum()
    }
    pub fn swap_used(&self) -> u64 {
        self.pagefiles.iter().map(|p| p.used).sum()
    }
    pub fn swap_free(&self) -> u64 {
        self.swap_total().saturating_sub(self.swap_used())
    }
}

#[repr(C)]
struct PagefileEntryHeader {
    next_offset: u32,
    total_size_pages: u32,
    total_in_use_pages: u32,
    peak_usage_pages: u32,
    name_len_bytes: u16,
    name_max_bytes: u16,
    name_ptr: usize,
}

type NtQuerySystemInformation = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

fn read_pagefiles(page_size: u64) -> Vec<PageFile> {
    let mut out = Vec::new();
    unsafe {
        let ntdll = GetModuleHandleW(crate::util::wide("ntdll.dll").as_ptr());
        if ntdll.is_null() {
            return out;
        }
        let Some(f) = GetProcAddress(ntdll, c"NtQuerySystemInformation".as_ptr().cast()) else {
            return out;
        };
        let nt: NtQuerySystemInformation = std::mem::transmute(f);
        let mut buf = vec![0u8; 4096];
        let mut needed: u32 = 0;
        loop {
            let status = nt(
                SYSTEM_PAGEFILE_INFORMATION,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut needed,
            );
            if status == 0 {
                break;
            }
            // STATUS_INFO_LENGTH_MISMATCH (0xC0000004) -> grow and retry
            if status as u32 == 0xC000_0004 && needed as usize > buf.len() {
                buf.resize(needed as usize + 256, 0);
                continue;
            }
            return out;
        }
        let mut off = 0usize;
        loop {
            let h = &*(buf.as_ptr().add(off) as *const PagefileEntryHeader);
            let name = if h.name_ptr != 0 && h.name_len_bytes > 0 {
                let n = h.name_len_bytes as usize / 2;
                let slice = std::slice::from_raw_parts(h.name_ptr as *const u16, n);
                String::from_utf16_lossy(slice)
            } else {
                String::new()
            };
            out.push(PageFile {
                name,
                total: h.total_size_pages as u64 * page_size,
                used: h.total_in_use_pages as u64 * page_size,
                peak: h.peak_usage_pages as u64 * page_size,
            });
            if h.next_offset == 0 {
                break;
            }
            off += h.next_offset as usize;
        }
    }
    out
}

/// Reads all memory figures. Returns None only when the core Windows calls fail.
pub fn read() -> Option<Memory> {
    let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut st) } == 0 {
        return None;
    }
    let mut pi: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    pi.cb = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    if unsafe { GetPerformanceInfo(&mut pi, pi.cb) } == 0 {
        return None;
    }
    let page = pi.PageSize as u64;
    Some(Memory {
        total_phys: st.ullTotalPhys,
        avail_phys: st.ullAvailPhys,
        cache: pi.SystemCache as u64 * page,
        commit_total: pi.CommitTotal as u64 * page,
        commit_limit: pi.CommitLimit as u64 * page,

        pagefiles: read_pagefiles(page),
    })
}
