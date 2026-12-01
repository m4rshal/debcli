//! lsblk: physical disks with their partitions as a tree, plus volumes that are not on a
//! physical disk (F04, F05).
//!
//! Columns: NAME SIZE TYPE MOUNTPOINTS. Options: -b (bytes), -f (FSTYPE, LABEL, FSAVAIL, FSUSE%),
//! -p (partition type and disk partition style), -n (no header).
//!
//! TYPE values: disk (physical disk), part (partition), vdisk (virtual disk, Windows extension),
//! vfs (virtual filesystem, Windows extension: a volume with no physical extents), net (network
//! drive), removable (removable drive, Windows extension), rom (optical), ram (RAM disk).
//! Partition numbers and disk layout need administrator rights; when they are not readable the
//! line says so instead of showing a value.

use crate::storage::{self, Disk, NEEDS_ADMIN, Volume};
use crate::util;

const HELP: &str = "\
Usage: lsblk [-b] [-f] [-p] [-n]
  -b  sizes in bytes
  -f  filesystem columns: FSTYPE, LABEL, FSAVAIL, FSUSE%
  -p  partition type (GPT/MBR names) and disk partition style
  -n  no header
Tree: PhysicalDriveN (disk) with PartitionN children. Volumes not on a physical disk are listed
at the top level with TYPE vfs, net, removable, rom or ram.
The partition table needs administrator rights; without it the disk shows the reason.";

struct Row {
    name: String,
    size: String,
    kind: String,
    mounts: String,
    fstype: String,
    label: String,
    fsavail: String,
    fsuse: String,
    parttype: String,
}

fn size_text(bytes: Option<u64>, raw: bool) -> String {
    match bytes {
        None => "-".to_string(),
        Some(b) if raw => b.to_string(),
        Some(b) => util::human_si(b),
    }
}

fn volume_label_for_row(v: &Volume) -> String {
    v.mounts
        .first()
        .map(|m| m.trim_end_matches('\\').to_string())
        .unwrap_or_else(|| {
            // No drive letter or mount point: show the GUID tail, never an invented letter.
            let tail = v.guid.trim_start_matches("\\\\?\\").trim_end_matches('\\');
            format!("Volume{}", tail)
        })
}

fn mounts_text(v: &Volume) -> String {
    v.mounts.join(" ")
}

fn fsuse(v: &Volume) -> String {
    match (v.total, v.free) {
        (Some(t), Some(f)) if t > 0 => format!("{}%", ((t - f) * 100) / t),
        _ => "-".to_string(),
    }
}

/// Volumes whose extents are on the given disk and partition offset.
fn volumes_on(vols: &[Volume], disk: u32, offset: u64) -> Vec<&Volume> {
    vols.iter()
        .filter(|v| {
            v.extents
                .iter()
                .any(|e| e.disk == disk && e.offset == offset)
        })
        .collect()
}

fn volumes_on_disk(vols: &[Volume], disk: u32) -> Vec<&Volume> {
    vols.iter()
        .filter(|v| v.extents.iter().any(|e| e.disk == disk))
        .collect()
}

fn volume_row(v: &Volume, name: String, raw: bool, kind: &str, parttype: String) -> Row {
    Row {
        name,
        size: size_text(v.total, raw),
        kind: kind.to_string(),
        mounts: mounts_text(v),
        fstype: v.fs.clone().unwrap_or_else(|| "-".to_string()),
        label: v.label.clone().unwrap_or_else(|| "-".to_string()),
        fsavail: size_text(v.free, raw),
        fsuse: fsuse(v),
        parttype,
    }
}

fn disk_rows(disk: &Disk, vols: &[Volume], raw: bool, out: &mut Vec<Row>) {
    let disk_kind = if disk.bus_virtual {
        "vdisk"
    } else if disk.removable {
        "removable"
    } else {
        "disk"
    };
    out.push(Row {
        name: format!("PhysicalDrive{}", disk.number),
        size: size_text(disk.size, raw),
        kind: disk_kind.to_string(),
        mounts: String::new(),
        fstype: String::new(),
        label: disk.model.clone().unwrap_or_default(),
        fsavail: String::new(),
        fsuse: String::new(),
        parttype: disk.style.clone().unwrap_or_else(|| "-".to_string()),
    });
    match &disk.partitions {
        Ok(parts) => {
            for (idx, p) in parts.iter().enumerate() {
                let last = idx + 1 == parts.len();
                let branch = if last { "└─" } else { "├─" };
                let matched = volumes_on(vols, disk.number, p.offset);
                let (mounts, fstype, label, fsavail, fsuse) = match matched.first() {
                    Some(v) => (
                        matched
                            .iter()
                            .flat_map(|v| v.mounts.clone())
                            .collect::<Vec<_>>()
                            .join(" "),
                        v.fs.clone().unwrap_or_else(|| "-".into()),
                        v.label.clone().unwrap_or_else(|| "-".into()),
                        size_text(v.free, raw),
                        fsuse(v),
                    ),
                    None => ("".into(), "".into(), "".into(), "".into(), "".into()),
                };
                out.push(Row {
                    name: format!("{}Partition{}", branch, p.number),
                    size: size_text(Some(p.length), raw),
                    kind: "part".to_string(),
                    mounts,
                    fstype,
                    label,
                    fsavail,
                    fsuse,
                    parttype: p
                        .name
                        .clone()
                        .map_or(p.kind.clone(), |n| format!("{} ({})", p.kind, n)),
                });
            }
        }
        Err(reason) => {
            // Partition numbers are unknown without the layout; list the volumes on this disk
            // by their extent, and say that the table itself was not readable.
            let mut on_disk = volumes_on_disk(vols, disk.number);
            on_disk.sort_by_key(|v| v.partition_number.unwrap_or(u32::MAX));
            out.push(Row {
                name: "└─(partition table not readable)".to_string(),
                size: "-".into(),
                kind: "-".into(),
                mounts: reason.to_string(),
                fstype: String::new(),
                label: String::new(),
                fsavail: String::new(),
                fsuse: String::new(),
                parttype: String::new(),
            });
            for (idx, v) in on_disk.iter().enumerate() {
                let branch = if idx + 1 == on_disk.len() {
                    "   └─"
                } else {
                    "   ├─"
                };
                let ext_len = v
                    .extents
                    .iter()
                    .find(|e| e.disk == disk.number)
                    .map(|e| e.length);
                let name = match v.partition_number {
                    Some(n) => format!("{}Partition{}", branch, n),
                    None => format!("{}(partition number: {})", branch, NEEDS_ADMIN),
                };
                let mut row = volume_row(v, name, raw, "part", String::new());
                row.size = size_text(ext_len, raw);
                out.push(row);
            }
        }
    }
}

pub fn run(prog: &str, args: &[String]) -> i32 {
    if util::wants_help(args) {
        println!("{}", HELP);
        return util::OK;
    }
    let (mut raw, mut fsmode, mut parttype, mut noheader) = (false, false, false, false);
    for a in args {
        match a.as_str() {
            "-b" => raw = true,
            "-f" => fsmode = true,
            "-p" => parttype = true,
            "-n" => noheader = true,
            s => return util::usage_err(prog, format!("unknown option '{}'", s)),
        }
    }

    let topo = storage::topology();
    let mut rows: Vec<Row> = Vec::new();

    // Physical disks (tree).
    for disk in &topo.disks {
        disk_rows(disk, &topo.volumes, raw, &mut rows);
    }
    // Volumes not on any physical disk: virtual filesystem, network, removable, optical, RAM.
    for v in topo.volumes.iter().filter(|v| v.extents.is_empty()) {
        let kind = storage::volume_kind(v);
        rows.push(volume_row(
            v,
            volume_label_for_row(v),
            raw,
            kind,
            String::new(),
        ));
    }

    if topo.disks.is_empty() && topo.volumes.is_empty() {
        return util::err_ret(prog, "cannot enumerate storage devices", util::FAIL);
    }

    let mut headers: Vec<&str> = vec!["NAME", "SIZE", "TYPE", "MOUNTPOINTS"];
    let mut right = vec![false, true, false, false];
    if fsmode {
        headers = vec![
            "NAME",
            "FSTYPE",
            "LABEL",
            "SIZE",
            "FSAVAIL",
            "FSUSE%",
            "MOUNTPOINTS",
        ];
        right = vec![false, false, false, true, true, true, false];
    }
    if parttype {
        headers.insert(headers.len() - 1, "PARTTYPE");
        right.insert(right.len() - 1, false);
    }
    let table: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            let mut cells = if fsmode {
                vec![
                    r.name.clone(),
                    r.fstype.clone(),
                    r.label.clone(),
                    r.size.clone(),
                    r.fsavail.clone(),
                    r.fsuse.clone(),
                    r.mounts.clone(),
                ]
            } else {
                vec![
                    r.name.clone(),
                    r.size.clone(),
                    r.kind.clone(),
                    r.mounts.clone(),
                ]
            };
            if parttype {
                let last = cells.len() - 1;
                cells.insert(last, r.parttype.clone());
            }
            cells
        })
        .collect();
    let text = util::render_table(&headers, &table, &right);
    if noheader {
        let skip = text.find('\n').map_or(0, |i| i + 1);
        print!("{}", &text[skip..]);
    } else {
        print!("{}", text);
    }
    // Values that Windows does not give to a normal user are shown as "-"; say why once.
    let needs_admin = topo
        .disks
        .iter()
        .any(|d| d.partitions.is_err() || d.size.is_none());
    if needs_admin {
        println!(
            "note: '-' means the value needs administrator rights or is not reported for that device."
        );
    }
    util::OK
}
