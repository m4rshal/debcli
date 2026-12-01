//! lsblk: lists Windows volumes (drive letters). Physical disk/partition topology is not shown.
//! Columns mirror util-linux: NAME, RM, SIZE, RO, TYPE, MOUNTPOINTS; -f adds filesystem data.

use crate::util;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

const HELP: &str = "\
Usage: lsblk [-b] [-f] [-n]
  -b  sizes in bytes     -f  filesystem columns (FSTYPE, LABEL, FSAVAIL, FSUSE%)
  -n  no header
Lists logical volumes (drive letters). Physical disks and partitions are not enumerated.";

struct Vol {
    root: String,
    drive_type: u32,
    total: u64,
    free: u64,
    fs: String,
    label: String,
}

fn volumes() -> Vec<Vol> {
    let mut buf = vec![0u16; 512];
    let n = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if n == 0 {
        return Vec::new();
    }
    buf.truncate(n);
    let mut out = Vec::new();
    for root in buf.split(|&c| c == 0).filter(|s| !s.is_empty()) {
        let mut w: Vec<u16> = root.to_vec();
        w.push(0);
        let root_str = util::from_wide(&w);
        let drive_type = unsafe { GetDriveTypeW(w.as_ptr()) };
        let (mut total, mut free) = (0u64, 0u64);
        let (mut fs, mut label) = (String::new(), String::new());
        // Disc drives without media fail these calls; leave their sizes at 0.
        let mut avail_to_caller = 0u64;
        let mut total_bytes = 0u64;
        let mut free_bytes = 0u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                w.as_ptr(),
                &mut avail_to_caller,
                &mut total_bytes,
                &mut free_bytes,
            )
        } != 0
        {
            total = total_bytes;
            free = avail_to_caller;
        }
        let mut lbl = [0u16; 261];
        let mut fsn = [0u16; 261];
        if unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                lbl.as_mut_ptr(),
                lbl.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fsn.as_mut_ptr(),
                fsn.len() as u32,
            )
        } != 0
        {
            label = util::from_wide(&lbl);
            fs = util::from_wide(&fsn);
        }
        out.push(Vol {
            root: root_str,
            drive_type,
            total,
            free,
            fs,
            label,
        });
    }
    out
}

fn type_name(t: u32) -> &'static str {
    match t {
        DRIVE_REMOVABLE | DRIVE_FIXED => "part",
        DRIVE_REMOTE => "net",
        DRIVE_CDROM => "rom",
        DRIVE_RAMDISK => "ram",
        _ => "other",
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let (mut bytes, mut fsmode, mut noheader) = (false, false, false);
    for a in args {
        match a.as_str() {
            "-b" => bytes = true,
            "-f" => fsmode = true,
            "-n" => noheader = true,
            s => return util::usage_err(prog, format!("unknown option '{}'", s)),
        }
    }
    let size = |b: u64| {
        if bytes {
            b.to_string()
        } else {
            util::human_si(b)
        }
    };
    let vols = volumes();
    if vols.is_empty() {
        return util::err_ret(prog, "cannot enumerate volumes", util::FAIL);
    }
    if !noheader {
        if fsmode {
            println!(
                "{:<8}{:<10}{:<16}{:>9}{:>8}  MOUNTPOINTS",
                "NAME", "FSTYPE", "LABEL", "FSAVAIL", "FSUSE%"
            );
        } else {
            println!(
                "{:<8}{:>3} {:>7} {:>3} {:<6}MOUNTPOINTS",
                "NAME", "RM", "SIZE", "RO", "TYPE"
            );
        }
    }
    for v in &vols {
        let name = v.root.trim_end_matches('\\').to_string();
        let rm = if v.drive_type == DRIVE_REMOVABLE {
            1
        } else {
            0
        };
        if fsmode {
            let pct = match ((v.total - v.free) * 100).checked_div(v.total) {
                Some(p) => format!("{}%", p),
                None => String::new(),
            };
            println!(
                "{:<8}{:<10}{:<16}{:>9}{:>8}  {}",
                name,
                v.fs,
                v.label,
                if v.total > 0 {
                    size(v.free)
                } else {
                    String::new()
                },
                pct,
                v.root
            );
        } else {
            println!(
                "{:<8}{:>3} {:>7} {:>3} {:<6}{}",
                name,
                rm,
                if v.total > 0 {
                    size(v.total)
                } else {
                    "0B".into()
                },
                0,
                type_name(v.drive_type),
                v.root
            );
        }
    }
    util::OK
}
