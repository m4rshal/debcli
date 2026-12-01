//! Storage topology for `lsblk` (F04, F05), built from Windows storage APIs.
//!
//! Layers:
//!   - Disks: \\.\PhysicalDriveN. Identity (model, bus, removable) and size are queried with
//!     no access rights, which works for normal users. The partition table
//!     (IOCTL_DISK_GET_DRIVE_LAYOUT_EX) needs read access, usually administrator rights. When that
//!     is denied the partition table is reported as "administrator rights required".
//!   - Volumes: every volume GUID (FindFirstVolume). Mount points, label, filesystem, drive type
//!     and size come from the volume APIs. Extents (IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS) and the
//!     partition number (IOCTL_DISK_GET_PARTITION_INFO_EX) link a volume to a physical partition.
//!     A volume with no extents is not on a physical disk; it is never assigned a PhysicalDrive
//!     or partition number.
//!
//! Every value is either read from Windows or marked absent (None). Nothing is invented.

use crate::util::{self, Handle};
use std::ffi::c_void;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::core::GUID;
/// GENERIC_READ access right (read-only device access; needs administrator rights for disks).
const GENERIC_READ_BIT: u32 = 0x8000_0000;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FindFirstVolumeW, FindNextVolumeW,
    FindVolumeClose, GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW,
    GetVolumePathNamesForVolumeNameW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DRIVE_LAYOUT_INFORMATION_EX, GET_LENGTH_INFORMATION, IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
    IOCTL_DISK_GET_LENGTH_INFO, IOCTL_DISK_GET_PARTITION_INFO_EX, IOCTL_STORAGE_QUERY_PROPERTY,
    PARTITION_INFORMATION_EX, STORAGE_PROPERTY_QUERY,
};

/// IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS (not exported by windows-sys 0.101): CTL_CODE(0x56, 0, METHOD_BUFFERED, FILE_ANY_ACCESS)
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;
const BUS_TYPE_VIRTUAL: u32 = 14;
const BUS_TYPE_FILE_BACKED_VIRTUAL: u32 = 15;

/// Why a value could not be read (shown instead of a number).
pub const NEEDS_ADMIN: &str = "administrator rights required";
pub const NOT_AVAILABLE: &str = "not available";

#[derive(Clone, Debug)]
pub struct Extent {
    pub disk: u32,
    pub offset: u64,
    pub length: u64,
}

#[derive(Clone, Debug)]
pub struct Volume {
    /// Volume GUID path with trailing backslash, e.g. \\?\Volume{...}\
    pub guid: String,
    /// Drive letter or mount point roots (e.g. "C:\").
    pub mounts: Vec<String>,
    pub label: Option<String>,
    pub fs: Option<String>,
    pub drive_type: u32,
    pub total: Option<u64>,
    pub free: Option<u64>,
    pub extents: Vec<Extent>,
    /// Partition number on its disk, when the volume's device reports it.
    pub partition_number: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Partition {
    pub number: u32,
    pub offset: u64,
    pub length: u64,
    /// "GPT: EFI System", "GPT: Microsoft Reserved", "MBR 0x07", … or a GUID.
    pub kind: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Disk {
    pub number: u32,
    pub model: Option<String>,
    pub bus_virtual: bool,
    pub removable: bool,
    pub size: Option<u64>,
    /// "GPT", "MBR", "RAW" or None when the layout could not be read.
    pub style: Option<String>,
    /// Partition table entries, or the reason they are unavailable.
    pub partitions: Result<Vec<Partition>, &'static str>,
}

/// Snapshot of everything `lsblk` needs.
pub struct Topology {
    pub disks: Vec<Disk>,
    pub volumes: Vec<Volume>,
}

fn wide_path(s: &str) -> Vec<u16> {
    util::wide(s)
}

/// Opens a device or volume with the given access (0 = query-only, no read/write rights).
fn open(path: &str, access: u32) -> Option<Handle> {
    let w = wide_path(path);
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        None
    } else {
        Handle::new(h)
    }
}

/// Calls DeviceIoControl; returns the number of bytes written to `out`, or None on failure.
fn ioctl(h: &Handle, code: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            h.raw(),
            code,
            if input.is_empty() {
                std::ptr::null()
            } else {
                input.as_ptr() as *const c_void
            },
            input.len() as u32,
            out.as_mut_ptr() as *mut c_void,
            out.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        None
    } else {
        Some(returned as usize)
    }
}

fn read_i64(b: &[u8], off: usize) -> i64 {
    i64::from_le_bytes(b[off..off + 8].try_into().unwrap_or([0; 8]))
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap_or([0; 4]))
}

/// Null-terminated ASCII string at `off` inside a descriptor buffer.
fn ascii_at(b: &[u8], off: usize) -> Option<String> {
    if off == 0 || off >= b.len() {
        return None;
    }
    let end = b[off..]
        .iter()
        .position(|&c| c == 0)
        .map(|p| off + p)
        .unwrap_or(b.len());
    let s = String::from_utf8_lossy(&b[off..end]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// Model string from STORAGE_DEVICE_DESCRIPTOR (vendor + product, trimmed).
fn disk_identity(h: &Handle) -> (Option<String>, bool, bool) {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: 0, // StorageDeviceProperty
        QueryType: 0,  // PropertyStandardQuery
        AdditionalParameters: [0],
    };
    let qb = unsafe {
        std::slice::from_raw_parts(
            &query as *const STORAGE_PROPERTY_QUERY as *const u8,
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>(),
        )
    };
    let mut out = vec![0u8; 1024];
    let n = match ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, qb, &mut out) {
        Some(n) => n,
        None => return (None, false, false),
    };
    // STORAGE_DEVICE_DESCRIPTOR: VendorIdOffset , ProductIdOffset  (byte offsets from struct start)
    let vendor = ascii_at(&out[..n], read_u32(&out, 12) as usize);
    let product = ascii_at(&out[..n], read_u32(&out, 16) as usize);
    let model = match (vendor, product) {
        (Some(v), Some(p)) => Some(format!("{} {}", v, p)),
        (None, Some(p)) => Some(p),
        (Some(v), None) => Some(v),
        (None, None) => None,
    };
    let removable = out[10] != 0; // RemovableMedia, BOOLEAN at byte 10
    let bus = read_u32(&out, 28); // BusType 
    let virtual_disk = bus == BUS_TYPE_VIRTUAL || bus == BUS_TYPE_FILE_BACKED_VIRTUAL;
    (model, virtual_disk, removable)
}

fn disk_length(h: &Handle) -> Option<u64> {
    let mut out = [0u8; std::mem::size_of::<GET_LENGTH_INFORMATION>()];
    let n = ioctl(h, IOCTL_DISK_GET_LENGTH_INFO, &[], &mut out)?;
    if n < 8 {
        return None;
    }
    let v = read_i64(&out, 0);
    if v > 0 { Some(v as u64) } else { None }
}

/// GPT partition type GUID -> readable name (well-known types only).
fn gpt_name(g: &GUID) -> String {
    let known = [
        ("C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "EFI System"),
        ("E3C9E316-0B5C-4DB8-817D-F92DF00215AE", "Microsoft Reserved"),
        ("EBD0A0A2-B9E5-4433-87C0-68B6B72699C7", "Basic data"),
        ("DE94BBA4-06D1-4D40-A16A-BFD50179D6AC", "Windows Recovery"),
        ("AF9B60A0-1431-4F62-BC68-3311714A69AD", "Windows LDM data"),
        (
            "5808C8AA-7E8F-42E0-85D2-E1E90434CFB3",
            "Windows LDM metadata",
        ),
    ];
    let text = format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2..]
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<String>()
    );
    for (guid, name) in known {
        if text.eq_ignore_ascii_case(guid) {
            return format!("GPT: {}", name);
        }
    }
    format!("GPT: {}", text)
}

/// Reads the partition table of a disk. Needs read access; returns the reason when denied.
fn disk_partitions(number: u32) -> (Option<String>, Result<Vec<Partition>, &'static str>) {
    let path = format!("\\\\.\\PhysicalDrive{}", number);
    let h = match open(&path, GENERIC_READ_BIT) {
        Some(h) => h,
        None => return (None, Err(NEEDS_ADMIN)),
    };
    let mut buf = vec![0u8; 64 * 1024];
    let n = match ioctl(&h, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, &[], &mut buf) {
        Some(n) => n,
        None => return (None, Err(NOT_AVAILABLE)),
    };
    if n < std::mem::size_of::<DRIVE_LAYOUT_INFORMATION_EX>() {
        return (None, Err(NOT_AVAILABLE));
    }
    parse_layout(&buf[..n])
}

/// Parses a filled DRIVE_LAYOUT_INFORMATION_EX buffer. Pure function (unit-tested with a
/// synthetic GPT layout, since the live read needs administrator rights).
pub fn parse_layout(buf: &[u8]) -> (Option<String>, Result<Vec<Partition>, &'static str>) {
    let n = buf.len();
    if n < std::mem::size_of::<DRIVE_LAYOUT_INFORMATION_EX>() {
        return (None, Err(NOT_AVAILABLE));
    }
    let style_code = read_u32(buf, 0);
    let style = match style_code {
        0 => Some("MBR".to_string()),
        1 => Some("GPT".to_string()),
        _ => Some("RAW".to_string()),
    };
    let count = read_u32(buf, 4) as usize;
    let entry_size = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let entries_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let mut parts = Vec::new();
    for i in 0..count {
        let off = entries_off + i * entry_size;
        if off + entry_size > n {
            break;
        }
        let e: PARTITION_INFORMATION_EX = unsafe {
            std::ptr::read_unaligned(buf.as_ptr().add(off) as *const PARTITION_INFORMATION_EX)
        };
        if e.PartitionStyle == 0 && e.PartitionNumber == 0 {
            continue;
        }
        let (kind, name) = if style_code == 1 {
            let g = unsafe { e.Anonymous.Gpt.PartitionType };
            let nm: Vec<u16> = unsafe { e.Anonymous.Gpt.Name.to_vec() };
            let label = util::from_wide(&nm);
            (
                gpt_name(&g),
                if label.is_empty() { None } else { Some(label) },
            )
        } else if style_code == 0 {
            let t = unsafe { e.Anonymous.Mbr.PartitionType };
            (format!("MBR 0x{:02X}", t), None)
        } else {
            ("RAW".to_string(), None)
        };
        parts.push(Partition {
            number: e.PartitionNumber,
            offset: e.StartingOffset as u64,
            length: e.PartitionLength as u64,
            kind,
            name,
        });
    }
    (style, Ok(parts))
}

fn disk_topology(number: u32) -> Option<Disk> {
    let path = format!("\\\\.\\PhysicalDrive{}", number);
    let h = open(&path, 0)?; // query-only: works without administrator rights
    let (model, bus_virtual, removable) = disk_identity(&h);
    let size = disk_length(&h);
    drop(h);
    let (style, partitions) = disk_partitions(number);
    Some(Disk {
        number,
        model,
        bus_virtual,
        removable,
        size,
        style,
        partitions,
    })
}

fn volume_extents(guid_no_slash: &str) -> (Vec<Extent>, Option<u32>) {
    let h = match open(guid_no_slash, 0) {
        Some(h) => h,
        None => return (Vec::new(), None),
    };
    let mut buf = vec![0u8; 4096];
    let mut extents = Vec::new();
    if let Some(n) = ioctl(&h, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], &mut buf) {
        let count = read_u32(&buf, 0) as usize;
        // DISK_EXTENT: DiskNumber u32, pad, StartingOffset i64, ExtentLength i64 (24 bytes), at offset 8
        for i in 0..count {
            let off = 8 + i * 24;
            if off + 24 > n {
                break;
            }
            let length = read_i64(&buf, off + 16);
            // A zero-length extent is not backing storage (virtual filesystems report one); skip it.
            if length > 0 {
                extents.push(Extent {
                    disk: read_u32(&buf, off),
                    offset: read_i64(&buf, off + 8) as u64,
                    length: length as u64,
                });
            }
        }
    }
    // Partition number from the volume's device, when it reports one.
    let mut pinfo = vec![0u8; std::mem::size_of::<PARTITION_INFORMATION_EX>()];
    // PartitionNumber is at byte 24 of PARTITION_INFORMATION_EX; numbers start at 1, so 0 means
    // "not a partition" (e.g. a virtual volume) and is reported as absent.
    let partition_number = ioctl(&h, IOCTL_DISK_GET_PARTITION_INFO_EX, &[], &mut pinfo)
        .map(|_| read_u32(&pinfo, 24))
        .filter(|n| *n > 0);
    (extents, partition_number)
}

fn volume_info(guid: &str) -> (Option<String>, Option<String>, Option<u64>, Option<u64>) {
    let root = wide_path(guid);
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let (label_s, fs_s) = unsafe {
        let ok = GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs.as_mut_ptr(),
            fs.len() as u32,
        );
        if ok != 0 {
            let l = util::from_wide(&label);
            let f = util::from_wide(&fs);
            (
                if l.is_empty() { None } else { Some(l) },
                if f.is_empty() { None } else { Some(f) },
            )
        } else {
            (None, None)
        }
    };
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let sized =
        unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } != 0;
    (
        label_s,
        fs_s,
        if sized { Some(total) } else { None },
        if sized { Some(free) } else { None },
    )
}

fn mount_points(guid: &str) -> Vec<String> {
    let w = wide_path(guid);
    let mut buf = vec![0u16; 1024];
    let mut needed: u32 = 0;
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            w.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    buf.split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(util::from_wide)
        .collect()
}

pub fn volumes() -> Vec<Volume> {
    let mut out = Vec::new();
    let mut name = [0u16; 512];
    let find = unsafe { FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32) };
    if find == INVALID_HANDLE_VALUE {
        return out;
    }
    loop {
        let guid = util::from_wide(&name);
        let mounts = mount_points(&guid);
        let drive_type = unsafe { GetDriveTypeW(wide_path(&guid).as_ptr()) };
        let (label, fs, total, free) = volume_info(&guid);
        let no_slash = guid.trim_end_matches('\\').to_string();
        let (extents, partition_number) = volume_extents(&no_slash);
        out.push(Volume {
            guid,
            mounts,
            label,
            fs,
            drive_type,
            total,
            free,
            extents,
            partition_number,
        });
        if unsafe { FindNextVolumeW(find, name.as_mut_ptr(), name.len() as u32) } == 0 {
            break;
        }
    }
    unsafe { FindVolumeClose(find) };
    out
}

/// Physical disks 0..max that respond. Missing numbers are skipped quietly.
pub fn disks(max: u32) -> Vec<Disk> {
    (0..max).filter_map(disk_topology).collect()
}

pub fn topology() -> Topology {
    Topology {
        disks: disks(32),
        volumes: volumes(),
    }
}

/// Classification for lsblk's TYPE column (F05). Windows extensions are named in the output
/// and documented in COMPATIBILITY.md.
pub fn volume_kind(v: &Volume) -> &'static str {
    match v.drive_type {
        DRIVE_REMOVABLE => "removable",
        DRIVE_REMOTE => "net",
        DRIVE_CDROM => "rom",
        DRIVE_RAMDISK => "ram",
        DRIVE_FIXED if v.extents.is_empty() => "vfs",
        DRIVE_FIXED => "part",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFI: [u8; 16] = [
        0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9,
        0x3B,
    ];
    const BASIC: [u8; 16] = [
        0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99,
        0xC7,
    ];

    /// Synthetic DRIVE_LAYOUT_INFORMATION_EX (GPT) with the given (number, offset, length, type).
    fn gpt_layout(parts: &[(u32, u64, u64, [u8; 16])]) -> Vec<u8> {
        let base = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
        let entry = std::mem::size_of::<PARTITION_INFORMATION_EX>();
        let mut buf = vec![0u8; base + entry * parts.len()];
        buf[0..4].copy_from_slice(&1u32.to_le_bytes());
        buf[4..8].copy_from_slice(&(parts.len() as u32).to_le_bytes());
        let style_off = std::mem::offset_of!(PARTITION_INFORMATION_EX, PartitionStyle);
        let start_off = std::mem::offset_of!(PARTITION_INFORMATION_EX, StartingOffset);
        let len_off = std::mem::offset_of!(PARTITION_INFORMATION_EX, PartitionLength);
        let num_off = std::mem::offset_of!(PARTITION_INFORMATION_EX, PartitionNumber);
        let union_off = std::mem::offset_of!(PARTITION_INFORMATION_EX, Anonymous);
        for (i, (num, off, len, ty)) in parts.iter().enumerate() {
            let o = base + i * entry;
            buf[o + style_off..o + style_off + 4].copy_from_slice(&1u32.to_le_bytes());
            buf[o + start_off..o + start_off + 8].copy_from_slice(&(*off as i64).to_le_bytes());
            buf[o + len_off..o + len_off + 8].copy_from_slice(&(*len as i64).to_le_bytes());
            buf[o + num_off..o + num_off + 4].copy_from_slice(&num.to_le_bytes());
            // GPT union: PartitionType GUID is the first field of the union
            buf[o + union_off..o + union_off + 16].copy_from_slice(ty);
        }
        buf
    }

    #[test]
    fn parses_gpt_layout_with_names_and_numbers() {
        let mib = 1024 * 1024u64;
        let buf = gpt_layout(&[(1, mib, 260 * mib, EFI), (3, 300 * mib, 1000 * mib, BASIC)]);
        let (style, parts) = parse_layout(&buf);
        assert_eq!(style.as_deref(), Some("GPT"));
        let parts = parts.expect("layout parses");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].number, 1);
        assert_eq!(parts[0].offset, mib);
        assert_eq!(parts[0].length, 260 * mib);
        assert_eq!(parts[0].kind, "GPT: EFI System");
        assert_eq!(parts[1].number, 3);
        assert_eq!(parts[1].kind, "GPT: Basic data");
    }

    #[test]
    fn short_layout_buffer_is_reported_not_parsed() {
        let (style, parts) = parse_layout(&[0u8; 8]);
        assert!(style.is_none());
        assert_eq!(parts.unwrap_err(), NOT_AVAILABLE);
    }

    #[test]
    fn volume_kinds_follow_drive_type_and_physical_extents() {
        let base = Volume {
            guid: String::new(),
            mounts: vec![],
            label: None,
            fs: None,
            drive_type: DRIVE_FIXED,
            total: None,
            free: None,
            extents: vec![],
            partition_number: None,
        };
        assert_eq!(volume_kind(&base), "vfs");
        let mut physical = base.clone();
        physical.extents = vec![Extent {
            disk: 0,
            offset: 1,
            length: 2,
        }];
        assert_eq!(volume_kind(&physical), "part");
        let mut removable = base.clone();
        removable.drive_type = DRIVE_REMOVABLE;
        assert_eq!(volume_kind(&removable), "removable");
        let mut net = base;
        net.drive_type = DRIVE_REMOTE;
        assert_eq!(volume_kind(&net), "net");
    }
}
