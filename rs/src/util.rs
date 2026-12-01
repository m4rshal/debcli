//! Shared helpers: exit codes, error output, UTF-16 conversion, size formatting, handle RAII.

use std::io::IsTerminal;

/// Exit codes (kept close to Linux conventions where they exist).
pub const OK: i32 = 0;
/// Generic failure, or "no match" for pgrep/pkill style commands.
pub const FAIL: i32 = 1;
/// Bad command line (Linux uses 2 for usage errors too).
pub const USAGE: i32 = 2;
/// Feature has no meaningful Windows equivalent; explicitly unsupported.
pub const UNSUPPORTED: i32 = 3;
/// Operation needs administrator rights that this process does not have.
pub const DENIED: i32 = 4;

pub fn err(prog: &str, msg: impl AsRef<str>) {
    eprintln!("{}: {}", prog, msg.as_ref());
}

pub fn usage_err(prog: &str, msg: impl AsRef<str>) -> i32 {
    err(prog, msg);
    eprintln!("Try '{} --help' for more information.", prog);
    USAGE
}

pub fn unsupported(prog: &str, what: &str, hint: &str) -> i32 {
    eprintln!("{}: {}: not supported on Windows. {}", prog, what, hint);
    UNSUPPORTED
}

/// Returns true if the argument list asks for help (`-h`, `--help`).
pub fn wants_help(args: &[String]) -> bool {
    args.iter().any(|a| a == "-h" || a == "--help")
}

/// Expands `-tulpn` into ['t','u','l','p','n']. Long options are returned untouched.
pub fn short_flags(arg: &str) -> Option<Vec<char>> {
    if arg.starts_with('-') && !arg.starts_with("--") && arg.len() > 1 {
        Some(arg[1..].chars().collect())
    } else {
        None
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// `free -h` style: 1536 MiB -> "1.5Gi", values >= 10 have no decimals.
pub fn human_iec(bytes: u64) -> String {
    scaled(bytes, 1024.0, &["", "Ki", "Mi", "Gi", "Ti", "Pi"])
}

/// `lsblk -h` style: 1000^3 bytes -> "1G" (SI-like, no "i").
pub fn human_si(bytes: u64) -> String {
    scaled(bytes, 1024.0, &["B", "K", "M", "G", "T", "P"])
}

fn scaled(bytes: u64, base: f64, units: &[&str]) -> String {
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= base && i + 1 < units.len() {
        v /= base;
        i += 1;
    }
    if i == 0 {
        return format!("{}{}", bytes, units[0]);
    }
    if v < 10.0 {
        format!("{:.1}{}", v, units[i])
    } else {
        format!("{:.0}{}", v, units[i])
    }
}

/// True when ANSI colour is appropriate (interactive stdout and NO_COLOR unset).
pub fn color_enabled() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

pub fn paint(on: bool, code: &str, text: &str) -> String {
    if on {
        format!("\x1b[{}m{}\x1b[0m", code, text)
    } else {
        text.to_string()
    }
}

/// Owned Win32 HANDLE, closed on drop. Null and INVALID_HANDLE_VALUE are treated as invalid.
pub struct Handle(pub windows_sys::Win32::Foundation::HANDLE);

impl Handle {
    pub fn new(h: windows_sys::Win32::Foundation::HANDLE) -> Option<Handle> {
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Handle(h))
        }
    }
    pub fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// Current Windows error as text.
pub fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}

/// Prints "prog: msg" to stderr and returns `code`, for `return util::err_ret(...)` chains.
pub fn err_ret(prog: &str, msg: impl AsRef<str>, code: i32) -> i32 {
    err(prog, msg);
    code
}

/// Display width of a string in terminal columns (CJK and wide characters count as two).
pub fn display_width(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

/// Prints a table whose column widths are computed from the content. Columns are separated by
/// at least two spaces; the last column is not padded (no trailing blanks). Widths use terminal
/// display width, so Unicode names align correctly. Nothing is truncated.
/// `right[i]` right-aligns column `i`.
pub fn render_table(headers: &[&str], rows: &[Vec<String>], right: &[bool]) -> String {
    layout(Some(headers), rows, right)
}

/// Same layout as `render_table`, without a header line (used by `ip -br`).
pub fn render_rows(rows: &[Vec<String>], right: &[bool]) -> String {
    layout(None, rows, right)
}

fn layout(headers: Option<&[&str]>, rows: &[Vec<String>], right: &[bool]) -> String {
    let cols = match headers {
        Some(h) => h.len(),
        None => rows.iter().map(|r| r.len()).max().unwrap_or(0),
    };
    let mut widths: Vec<usize> = vec![0; cols];
    if let Some(h) = headers {
        for (i, name) in h.iter().enumerate() {
            widths[i] = display_width(name);
        }
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(cols) {
            widths[i] = widths[i].max(display_width(cell));
        }
    }
    let mut out = String::new();
    let line = |cells: Vec<&str>, out: &mut String| {
        let mut text = String::new();
        for (i, cell) in cells.iter().enumerate() {
            let last = i + 1 == cols;
            let pad = widths[i].saturating_sub(display_width(cell));
            let is_right = right.get(i).copied().unwrap_or(false);
            if is_right {
                text.push_str(&" ".repeat(pad));
                text.push_str(cell);
            } else {
                text.push_str(cell);
                if !last {
                    text.push_str(&" ".repeat(pad));
                }
            }
            if !last {
                text.push_str("  ");
            }
        }
        out.push_str(text.trim_end());
        out.push('\n');
    };
    if let Some(h) = headers {
        line(h.to_vec(), &mut out);
    }
    for row in rows {
        let cells: Vec<&str> = (0..cols)
            .map(|i| row.get(i).map(String::as_str).unwrap_or(""))
            .collect();
        line(cells, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iec_sizes_match_free_style() {
        assert_eq!(human_iec(0), "0");
        assert_eq!(human_iec(512), "512");
        assert_eq!(human_iec(1024 * 1024), "1.0Mi");
        assert_eq!(human_iec(15 * 1024 * 1024 * 1024), "15Gi");
        assert_eq!(human_iec(1536 * 1024 * 1024), "1.5Gi");
    }

    #[test]
    fn si_sizes_match_lsblk_style() {
        assert_eq!(human_si(400 * 1000 * 1000 * 1000), "373G");
        assert_eq!(human_si(1024u64.pow(4) * 2), "2.0T");
    }

    #[test]
    fn short_flags_expands_clusters() {
        assert_eq!(short_flags("-tulpn"), Some(vec!['t', 'u', 'l', 'p', 'n']));
        assert_eq!(
            short_flags("--all"),
            None.or(short_flags("--all")).filter(|_| false)
        );
        assert_eq!(short_flags("file"), None);
        assert_eq!(short_flags("-"), None);
    }

    #[test]
    fn wide_round_trip_keeps_unicode() {
        let s = "テスト file.txt";
        assert_eq!(from_wide(&wide(s)), s);
    }
}
