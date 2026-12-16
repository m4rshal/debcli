use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("DEBCLI_SETUP_VERSION");
const OWNER: &str = "m4rshal.Debcli";
const REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\m4rshal.Debcli";
const ENV_KEY: &str = r"HKCU\Environment";
const SETUP_MARKER: &str = ".debcli-setup-owned";
const BEGIN: &str = "# >>> debcli managed block >>>";
const END: &str = "# <<< debcli managed block <<<";

const PAYLOAD: [(&str, &[u8]); 3] = [
    ("share/debcli-compat.ps1", include_bytes!(env!("DEBCLI_COMPAT_PS1"))),
    ("config/debcli.default.json", include_bytes!(env!("DEBCLI_DEFAULT_CONFIG"))),
    ("rs/target/release/debcli.exe", include_bytes!(env!("DEBCLI_SETUP_EXE"))),
];

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(io::Error::other(message.into()).into())
}

fn parse_version(value: &str) -> Result<(u64, u64, u64)> {
    let parts: Vec<u64> = value.split('.').map(str::parse).collect::<std::result::Result<_, _>>()?;
    if parts.len() != 3 {
        return fail(format!("バージョン形式が不正です: {value}"));
    }
    Ok((parts[0], parts[1], parts[2]))
}

fn now_stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

fn profile_block(loader: &str, separator: bool) -> String {
    let escaped = loader.replace('\'', "''");
    let marker = if separator { format!("{BEGIN} sep") } else { BEGIN.to_owned() };
    format!("{marker}\r\nif (Test-Path -LiteralPath '{escaped}') {{ . '{escaped}' }}\r\n{END}")
}

fn add_profile_block(text: &str, loader: &str) -> Result<(String, &'static str)> {
    if let Some(start) = text.find(BEGIN) {
        let end_start = text[start..].find(END).map(|n| start + n)
            .ok_or_else(|| io::Error::other("PowerShell Profile のdebcli管理ブロックが壊れています。"))?;
        let end = end_start + END.len();
        let separator = text[start..].starts_with(&format!("{BEGIN} sep"));
        let block = profile_block(loader, separator);
        let updated = format!("{}{}{}", &text[..start], block, &text[end..]);
        let state = if updated == text { "unchanged" } else { "updated" };
        Ok((updated, state))
    } else {
        let separator = !text.is_empty() && !text.ends_with('\n');
        let mut updated = text.to_owned();
        if separator { updated.push_str("\r\n"); }
        updated.push_str(&profile_block(loader, separator));
        updated.push_str("\r\n");
        Ok((updated, "installed"))
    }
}

fn remove_profile_block(text: &str) -> Result<(String, &'static str)> {
    let Some(start) = text.find(BEGIN) else {
        return Ok((text.to_owned(), "absent"));
    };
    let end_start = text[start..].find(END).map(|n| start + n)
        .ok_or_else(|| io::Error::other("PowerShell Profile のdebcli管理ブロックが壊れています。"))?;
    let mut end = end_start + END.len();
    if text[end..].starts_with("\r\n") { end += 2; }
    let mut start = start;
    if text[start..].starts_with(&format!("{BEGIN} sep"))
        && start >= 2 && &text[start - 2..start] == "\r\n"
    {
        start -= 2;
    }
    Ok((format!("{}{}", &text[..start], &text[end..]), "removed"))
}

#[cfg(windows)]
fn reg_output(args: &[String]) -> Result<Output> {
    let system_root = std::env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::other("SystemRoot がありません。"))?;
    let exe = PathBuf::from(system_root).join("System32").join("reg.exe");
    Ok(Command::new(exe).args(args).output()?)
}

#[cfg(windows)]
fn query_reg_value(key: &str, name: &str) -> Result<Option<String>> {
    let out = reg_output(&["query".into(), key.into(), "/v".into(), name.into(), "/reg:64".into()])?;
    if !out.status.success() {
        if out.status.code() == Some(1) { return Ok(None); }
        return fail(format!("レジストリ値を確認できません ({name}): {}", String::from_utf8_lossy(&out.stderr)));
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut fields = line.split_whitespace();
        if fields.next().is_some_and(|field| field.eq_ignore_ascii_case(name)) {
            let _kind = fields.next();
            let value = fields.collect::<Vec<_>>().join(" ");
            return Ok(Some(value));
        }
    }
    Ok(None)
}

#[cfg(windows)]
fn query_key() -> Result<bool> {
    let out = reg_output(&["query".into(), REG_KEY.into(), "/reg:64".into()])?;
    if out.status.success() { return Ok(true); }
    if out.status.code() == Some(1) { return Ok(false); }
    fail(format!("製品登録を確認できません: {}", String::from_utf8_lossy(&out.stderr)))
}

#[cfg(windows)]
fn query_value(name: &str) -> Result<Option<String>> {
    if !query_key()? { return Ok(None); }
    query_reg_value(REG_KEY, name)
}

#[cfg(windows)]
fn set_value(key: &str, name: &str, kind: &str, value: &str) -> Result<()> {
    let out = reg_output(&[
        "add".into(), key.into(), "/v".into(), name.into(),
        "/t".into(), kind.into(), "/d".into(), value.into(),
        "/f".into(), "/reg:64".into()
    ])?;
    if !out.status.success() {
        return fail(format!("レジストリ登録に失敗しました ({name}): {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_registration() -> Result<Option<String>> {
    if !query_key()? { return Ok(None); }
    if query_value("DebcliOwner")?.as_deref() == Some(OWNER) {
        return Ok(query_value("DisplayVersion")?);
    }
    fail("m4rshal.Debcli の管理対象外の製品登録があります。")
}

#[cfg(windows)]
fn register(setup_exe: &Path, install_root: &Path) -> Result<()> {
    if let Some(owner) = query_value("DebcliOwner")? {
        if owner != OWNER { return fail("管理対象外の製品登録があります。"); }
    }
    let exe = setup_exe.to_str().ok_or_else(|| io::Error::other("Setup のパスが不正です。"))?;
    let root = install_root.to_str().ok_or_else(|| io::Error::other("導入先のパスが不正です。"))?;
    for (name, value) in [
        ("DebcliOwner", OWNER),
        ("DisplayName", "debcli"),
        ("DisplayVersion", VERSION),
        ("Publisher", "m4rshal"),
        ("InstallLocation", root),
        ("URLInfoAbout", "https://github.com/m4rshal/debcli"),
    ] {
        set_value(REG_KEY, name, "REG_SZ", value)?;
    }
    set_value(REG_KEY, "UninstallString", "REG_SZ", &format!("\"{exe}\" uninstall"))?;
    set_value(REG_KEY, "QuietUninstallString", "REG_SZ", &format!("\"{exe}\" uninstall --silent"))?;
    set_value(REG_KEY, "NoModify", "REG_DWORD", "1")?;
    Ok(())
}

#[cfg(windows)]
fn unregister() -> Result<()> {
    if !query_key()? { return Ok(()); }
    if query_value("DebcliOwner")?.as_deref() != Some(OWNER) {
        return fail("管理対象外の製品登録は削除しません。");
    }
    let out = reg_output(&["delete".into(), REG_KEY.into(), "/f".into(), "/reg:64".into()])?;
    if !out.status.success() {
        return fail(format!("製品登録を削除できません: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

#[cfg(windows)]
fn local_app_data() -> Result<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("LOCALAPPDATA がありません。"))?);
    if !path.is_absolute() { return fail("LOCALAPPDATA が不正です。"); }
    Ok(path)
}

#[cfg(windows)]
fn is_reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

#[cfg(windows)]
fn checked_metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_reparse(&meta) => fail(format!("再解析ポイントは使用できません: {}", path.display())),
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
fn persist_setup() -> Result<PathBuf> {
    let root = local_app_data()?.join("DebcliSetup");
    let marker = root.join(SETUP_MARKER);
    match checked_metadata(&root)? {
        Some(meta) => {
            if !meta.is_dir() { return fail("Setup の配置先が通常のディレクトリではありません。"); }
            let marker_meta = checked_metadata(&marker)?
                .ok_or_else(|| io::Error::other("Setup の所有マーカーがありません。"))?;
            if !marker_meta.is_file() || fs::read(&marker)? != OWNER.as_bytes() {
                return fail("管理対象外の DebcliSetup ディレクトリがあります。");
            }
        }
        None => {
            fs::create_dir(&root)?;
            fs::write(&marker, OWNER.as_bytes())?;
        }
    }

    let bytes = fs::read(std::env::current_exe()?)?;
    let mut dest = root.join(format!("Debcli-Setup-{VERSION}-windows-x64.exe"));
    let mut suffix = 0u32;
    loop {
        match checked_metadata(&dest)? {
            Some(meta) => {
                if !meta.is_file() { return fail("Setup の配置先がファイルではありません。"); }
                if fs::read(&dest)? == bytes { break; }
                suffix = suffix.checked_add(1).ok_or_else(|| io::Error::other("Setup の配置名を確保できません。"))?;
                dest = root.join(format!("Debcli-Setup-{VERSION}-{suffix}-windows-x64.exe"));
            }
            None => {
                match OpenOptions::new().write(true).create_new(true).open(&dest) {
                    Ok(mut file) => {
                        if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                            drop(file);
                            let _ = fs::remove_file(&dest);
                            return Err(error.into());
                        }
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
    Ok(dest)
}

#[cfg(windows)]
fn documents_dir() -> Result<PathBuf> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid { data1: u32, data2: u16, data3: u16, data4: [u8; 8] }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }
    const DOCUMENTS: Guid = Guid {
        data1: 0xFDD39AD0, data2: 0x238F, data3: 0x46AF,
        data4: [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7],
    };
    let mut raw: *mut u16 = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&DOCUMENTS, 0, std::ptr::null_mut(), &mut raw) };
    if hr < 0 || raw.is_null() { return fail(format!("Documents フォルダーを取得できません (HRESULT 0x{:08X})", hr as u32)); }
    let mut len = 0usize;
    unsafe { while *raw.add(len) != 0 { len += 1; } }
    let path = PathBuf::from(std::ffi::OsString::from_wide(unsafe { std::slice::from_raw_parts(raw, len) }));
    unsafe { CoTaskMemFree(raw.cast()); }
    Ok(path)
}

#[cfg(windows)]
fn pwsh_available() -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false; };
    for dir in std::env::split_paths(&path) {
        if dir.join("pwsh.exe").is_file() || dir.join("pwsh").is_file() { return true; }
    }
    std::env::var_os("ProgramFiles").is_some_and(|root| PathBuf::from(root).join("PowerShell/7/pwsh.exe").is_file())
}

#[cfg(windows)]
fn profile_targets() -> Result<Vec<PathBuf>> {
    let docs = documents_dir()?;
    let mut targets = vec![docs.join("WindowsPowerShell").join("Microsoft.PowerShell_profile.ps1")];
    if pwsh_available() {
        let p7 = docs.join("PowerShell").join("Microsoft.PowerShell_profile.ps1");
        if !targets.contains(&p7) { targets.push(p7); }
    }
    Ok(targets)
}

#[cfg(windows)]
fn decode_ansi(bytes: &[u8]) -> Result<String> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MultiByteToWideChar(code_page: u32, flags: u32, input: *const u8, input_len: i32, output: *mut u16, output_len: i32) -> i32;
    }
    const CP_ACP: u32 = 0;
    let len = i32::try_from(bytes.len())?;
    let needed = unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if needed <= 0 { return fail("Profile のANSI文字コードを読み取れません。"); }
    let mut wide = vec![0u16; needed as usize];
    let written = unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), needed) };
    if written <= 0 { return fail("Profile のANSI文字コードを変換できません。"); }
    let _ = std::marker::PhantomData::<*mut c_void>;
    Ok(String::from_utf16_lossy(&wide))
}

#[cfg(windows)]
fn encode_ansi(text: &str) -> Result<Vec<u8>> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(code_page: u32, flags: u32, input: *const u16, input_len: i32, output: *mut u8, output_len: i32, default_char: *const i8, used_default: *mut i32) -> i32;
    }
    const CP_ACP: u32 = 0;
    let wide: Vec<u16> = text.encode_utf16().collect();
    let len = i32::try_from(wide.len())?;
    let needed = unsafe { WideCharToMultiByte(CP_ACP, 0, wide.as_ptr(), len, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null_mut()) };
    if needed <= 0 { return fail("Profile のANSI文字コードを変換できません。"); }
    let mut bytes = vec![0u8; needed as usize];
    let written = unsafe { WideCharToMultiByte(CP_ACP, 0, wide.as_ptr(), len, bytes.as_mut_ptr(), needed, std::ptr::null(), std::ptr::null_mut()) };
    if written <= 0 { return fail("Profile のANSI文字コードを書き込めません。"); }
    Ok(bytes)
}

#[cfg(windows)]
fn read_profile(path: &Path) -> Result<(String, bool)> {
    if !path.exists() { return Ok((String::new(), true)); }
    let bytes = fs::read(path)?;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Ok((String::from_utf8_lossy(&bytes[3..]).into_owned(), true));
    }
    match String::from_utf8(bytes.clone()) {
        Ok(text) => Ok((text, true)),
        Err(_) => Ok((decode_ansi(&bytes)?, false)),
    }
}

#[cfg(windows)]
fn write_profile(path: &Path, text: &str, utf8: bool) -> Result<()> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let bytes = if utf8 {
        let mut data = vec![0xEF, 0xBB, 0xBF];
        data.extend_from_slice(text.as_bytes());
        data
    } else {
        encode_ansi(text)?
    };
    fs::write(path, bytes)?;
    Ok(())
}

#[cfg(windows)]
fn backup_profile(path: &Path, backup_dir: &Path) -> Result<()> {
    if !path.is_file() { return Ok(()); }
    fs::create_dir_all(backup_dir)?;
    let leaf = path.file_name().and_then(|n| n.to_str()).unwrap_or("profile.ps1");
    let mut backup = backup_dir.join(format!("{leaf}.{}.bak", now_stamp()));
    let mut suffix = 0u32;
    while backup.exists() {
        suffix += 1;
        backup = backup_dir.join(format!("{leaf}.{}-{suffix}.bak", now_stamp()));
    }
    fs::copy(path, backup)?;
    Ok(())
}

#[cfg(windows)]
fn update_profiles(loader: &Path, backup_dir: &Path) -> Result<()> {
    let loader = loader.to_str().ok_or_else(|| io::Error::other("Loader のパスが不正です。"))?;
    for target in profile_targets()? {
        let (original, utf8) = read_profile(&target)?;
        let (updated, state) = add_profile_block(&original, loader)?;
        if state != "unchanged" {
            backup_profile(&target, backup_dir)?;
            write_profile(&target, &updated, utf8)?;
        }
        println!("  [ok] Profile {state}: {}", target.display());
    }
    Ok(())
}

#[cfg(windows)]
fn remove_profiles(backup_dir: &Path) -> Result<()> {
    for target in profile_targets()? {
        let (original, utf8) = read_profile(&target)?;
        let (updated, state) = remove_profile_block(&original)?;
        if state == "removed" {
            backup_profile(&target, backup_dir)?;
            write_profile(&target, &updated, utf8)?;
        }
        println!("  [ok] Profile {state}: {}", target.display());
    }
    Ok(())
}

#[cfg(windows)]
fn user_path() -> Result<String> {
    Ok(query_reg_value(ENV_KEY, "Path")?.unwrap_or_default())
}

#[cfg(windows)]
fn set_user_path(value: &str) -> Result<()> {
    set_value(ENV_KEY, "Path", "REG_EXPAND_SZ", value)?;
    Ok(())
}

#[cfg(windows)]
fn update_user_path(bin_dir: &Path, remove: bool) -> Result<&'static str> {
    let bin = bin_dir.to_string_lossy().to_string();
    let current = user_path()?;
    let entries: Vec<String> = current.split(';').filter(|v| !v.is_empty()).map(str::to_owned).collect();
    let contains = entries.iter().any(|entry| entry.eq_ignore_ascii_case(&bin));
    let next: Vec<String> = if remove {
        entries.into_iter().filter(|entry| !entry.eq_ignore_ascii_case(&bin)).collect()
    } else if contains {
        entries
    } else {
        let mut values = entries;
        values.push(bin);
        values
    };
    if next.join(";") == current { return Ok(if remove { "absent" } else { "unchanged" }); }
    set_user_path(&next.join(";"))?;
    Ok(if remove { "removed" } else { "added" })
}

#[cfg(windows)]
fn notify_environment_changed() {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageTimeoutW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: *const u16, flags: u32, timeout: u32, result: *mut usize) -> *mut c_void;
    }
    let environment: Vec<u16> = "Environment\0".encode_utf16().collect();
    unsafe {
        let _ = SendMessageTimeoutW(0xFFFFusize as *mut c_void, 0x001A, 0, environment.as_ptr(), 0x0002, 5000, std::ptr::null_mut());
    }
}

#[cfg(windows)]
fn safe_command_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(windows)]
fn command_names(exe: &Path) -> Result<Vec<String>> {
    let out = Command::new(exe).arg("list").output()?;
    if !out.status.success() {
        return fail(format!("debcli list に失敗しました: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let names: Vec<String> = String::from_utf8_lossy(&out.stdout).lines()
        .map(str::trim).filter(|line| safe_command_name(line)).map(str::to_owned).collect();
    if names.is_empty() { return fail("debcli list からコマンド一覧を取得できません。"); }
    Ok(names)
}

#[cfg(windows)]
fn install_files(install_root: &Path) -> Result<()> {
    let bin = install_root.join("bin");
    let config = install_root.join("config");
    let share = install_root.join("share");
    let backup = install_root.join("backup");
    for dir in [&bin, &config, &share, &backup] { fs::create_dir_all(dir)?; }

    let exe = bin.join("debcli.exe");
    let compat = share.join("debcli-compat.ps1");
    let default_config = config.join("debcli.json");
    let mut exe_bytes: Option<&[u8]> = None;
    for (relative, bytes) in PAYLOAD {
        if relative == "rs/target/release/debcli.exe" {
            exe_bytes = Some(bytes);
            fs::write(&exe, bytes)?;
        } else if relative == "share/debcli-compat.ps1" {
            fs::write(&compat, bytes)?;
        } else if relative == "config/debcli.default.json" && !default_config.exists() {
            fs::write(&default_config, bytes)?;
        }
    }
    let exe_bytes = exe_bytes.ok_or_else(|| io::Error::other("debcli.exe payload がありません。"))?;
    println!("  [ok] binary: {}", exe.display());
    println!("  [ok] PowerShell compatibility loader: {}", compat.display());
    if default_config.exists() { println!("  [ok] config kept: {}", default_config.display()); }

    let names = command_names(&exe)?;
    let manifest = share.join("commands.txt");
    let previous: Vec<String> = if manifest.is_file() {
        fs::read_to_string(&manifest)?.lines().map(str::trim).filter(|s| safe_command_name(s)).map(str::to_owned).collect()
    } else { Vec::new() };

    for name in &names {
        let link = bin.join(format!("{name}.exe"));
        if link.exists() {
            let same = fs::read(&link).map(|bytes| bytes == exe_bytes).unwrap_or(false);
            if same { continue; }
            backup_profile(&link, &backup)?;
            fs::remove_file(&link)?;
        }
        match fs::hard_link(&exe, &link) {
            Ok(()) => {}
            Err(_) => fs::copy(&exe, &link).map(|_| ())?,
        }
    }
    for stale in previous.iter().filter(|name| !names.contains(name)) {
        let path = bin.join(format!("{stale}.exe"));
        if path.is_file() {
            let _ = fs::remove_file(path);
        }
    }
    fs::write(&manifest, names.join("\n"))?;
    println!("  [ok] commands: {} entries", names.len());
    Ok(())
}

#[cfg(windows)]
fn remove_install_files(install_root: &Path) -> Result<()> {
    let bin = install_root.join("bin");
    let share = install_root.join("share");
    let manifest = share.join("commands.txt");
    let names: Vec<String> = if manifest.is_file() {
        fs::read_to_string(&manifest)?.lines().map(str::trim).filter(|s| safe_command_name(s)).map(str::to_owned).collect()
    } else { Vec::new() };

    for name in names {
        let path = bin.join(format!("{name}.exe"));
        if path.is_file() { fs::remove_file(path)?; }
    }
    for path in [bin.join("debcli.exe"), share.join("debcli-compat.ps1"), manifest] {
        if path.is_file() { fs::remove_file(path)?; }
    }
    for dir in [bin, share] {
        if dir.is_dir() && fs::read_dir(&dir)?.next().is_none() { fs::remove_dir(dir)?; }
    }
    println!("  [ok] program binaries and compatibility loader removed");
    println!("  [ok] user config and backups retained");
    Ok(())
}

#[cfg(windows)]
fn status() -> Result<()> {
    let root = local_app_data()?.join("Programs").join("debcli");
    let exe = root.join("bin").join("debcli.exe");
    if let Some(version) = query_value("DisplayVersion")? {
        if exe.is_file() {
            println!("debcli: installed ({version})");
            println!("Location: {}", root.display());
        } else {
            println!("debcli: registration exists, but program files are missing");
            return fail("Setup 登録とインストールファイルが一致しません。repair を実行してください。");
        }
    } else if exe.is_file() {
        let out = Command::new(exe).arg("--version").output()?;
        println!("debcli: files present, no Setup registration ({})", String::from_utf8_lossy(&out.stdout).trim());
    } else {
        println!("debcli: not installed");
    }
    Ok(())
}

fn help() {
    println!("debcli Setup {VERSION}");
    println!("setup [install|update|repair|uninstall|status] [--silent]");
    println!("setup --help / --version");
}

#[cfg(windows)]
fn run() -> Result<()> {
    let mut action: Option<String> = None;
    let mut silent = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--silent" if !silent => silent = true,
            "-h" | "--help" => { help(); return Ok(()); }
            "-v" | "--version" => { println!("debcli Setup {VERSION}"); return Ok(()); }
            "install" | "update" | "repair" | "uninstall" | "status" if action.is_none() => action = Some(arg),
            _ => return fail(format!("不正な引数: {arg}")),
        }
    }
    let action = action.as_deref().unwrap_or("install");
    if action == "status" { return status(); }

    let existing = validate_registration()?;
    if action != "uninstall" {
        if let Some(version) = existing.as_deref() {
            if parse_version(version)? > parse_version(VERSION)? {
                return fail("新しいバージョンが導入済みです。ダウングレードは許可されません。");
            }
        }
    }
    if !silent {
        println!("debcli Setup {VERSION}\n操作: {action}");
        print!("続行しますか？ [y/N] ");
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("中止しました。");
            std::process::exit(1602);
        }
    }

    let install_root = local_app_data()?.join("Programs").join("debcli");
    match action {
        "install" | "update" | "repair" => {
            println!("[1/5] Setup を永続配置しています...");
            let setup = persist_setup()?;
            println!("[2/5] debcli 本体とコマンドを配置しています...");
            install_files(&install_root)?;
            println!("[3/5] PowerShell Profile を設定しています...");
            update_profiles(&install_root.join("share").join("debcli-compat.ps1"), &install_root.join("backup"))?;
            println!("[4/5] ユーザー PATH を設定しています...");
            let path_state = update_user_path(&install_root.join("bin"), false)?;
            println!("  [ok] user PATH: {path_state}");
            println!("[5/5] Windows アプリ登録を更新しています...");
            register(&setup, &install_root)?;
            notify_environment_changed();
            println!("\ndebcli {VERSION} の{action}が完了しました。新しいターミナルを開くとコマンドを使用できます。");
        }
        "uninstall" => {
            println!("[1/3] PowerShell Profile から管理ブロックを削除しています...");
            remove_profiles(&install_root.join("backup"))?;
            println!("[2/3] ユーザー PATH を削除しています...");
            let path_state = update_user_path(&install_root.join("bin"), true)?;
            println!("  [ok] user PATH: {path_state}");
            println!("[3/3] debcli 本体を削除しています...");
            remove_install_files(&install_root)?;
            unregister()?;
            notify_environment_changed();
            println!("\ndebcli を削除しました。ユーザー設定・バックアップ・Setup 本体は保持されています。");
        }
        _ => return fail("不明な操作です。"),
    }
    Ok(())
}

#[cfg(not(windows))]
fn run() -> Result<()> {
    fail("Windows 専用です。")
}

fn main() {
    if let Err(error) = run() {
        eprintln!("debcli Setup: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(parse_version("0.10.0").unwrap() > parse_version("0.9.9").unwrap());
        assert!(parse_version("1.0.0").unwrap() > parse_version("0.99.99").unwrap());
        assert_eq!(parse_version("0.1.0").unwrap(), (0, 1, 0));
    }

    #[test]
    fn invalid_versions_are_rejected() {
        assert!(parse_version("0.1").is_err());
        assert!(parse_version("0.1.0.1").is_err());
        assert!(parse_version("v0.1.0").is_err());
        assert!(parse_version("0.x.0").is_err());
    }

    #[test]
    fn profile_block_is_added_without_touching_existing_content() {
        let original = "Write-Host 'keep this'\r\n";
        let (updated, state) = add_profile_block(original, r"C:\Users\tester\debcli-compat.ps1").unwrap();
        assert_eq!(state, "installed");
        assert!(updated.starts_with(original));
        assert!(updated.contains(BEGIN));
        assert!(updated.contains(r"C:\Users\tester\debcli-compat.ps1"));
    }

    #[test]
    fn profile_block_is_updated_and_removed() {
        let original = "before\r\n# >>> debcli managed block >>> sep\r\nold\r\n# <<< debcli managed block <<<\r\nafter\r\n";
        let (updated, state) = add_profile_block(original, r"C:\Program Files\debcli\loader.ps1").unwrap();
        assert_eq!(state, "updated");
        assert!(updated.starts_with("before\r\n"));
        assert!(updated.ends_with("after\r\n"));
        assert!(updated.contains("C:\\Program Files\\debcli\\loader.ps1"));
        let (removed, state) = remove_profile_block(&updated).unwrap();
        assert_eq!(state, "removed");
        assert_eq!(removed, "before\r\nafter\r\n");
    }

    #[test]
    fn malformed_profile_block_is_rejected() {
        assert!(add_profile_block("# >>> debcli managed block >>>\n", "loader.ps1").is_err());
        assert!(remove_profile_block("# >>> debcli managed block >>>\n").is_err());
    }
}
