use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("DEBCLI_SETUP_VERSION");
const OWNER: &str = "m4rshal.Debcli";
const REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\m4rshal.Debcli";
const SETUP_MARKER: &str = ".debcli-setup-owned";

const PAYLOAD: [(&str, &[u8]); 6] = [
    ("install.ps1", include_bytes!(env!("DEBCLI_INSTALL_PS1"))),
    ("uninstall.ps1", include_bytes!(env!("DEBCLI_UNINSTALL_PS1"))),
    ("lib/common.ps1", include_bytes!(env!("DEBCLI_COMMON_PS1"))),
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

#[cfg(windows)]
fn reg_output(args: &[String]) -> Result<Output> {
    let system_root = std::env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::other("SystemRoot がありません。"))?;
    let exe = PathBuf::from(system_root).join("System32").join("reg.exe");
    Ok(Command::new(exe).args(args).output()?)
}

#[cfg(windows)]
fn query_key() -> Result<Option<String>> {
    let out = reg_output(&["query".into(), REG_KEY.into(), "/reg:64".into()])?;
    if out.status.success() {
        return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
    }
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    fail(format!("製品登録を確認できません: {}", String::from_utf8_lossy(&out.stderr)))
}

#[cfg(windows)]
fn query_value(name: &str) -> Result<Option<String>> {
    if query_key()?.is_none() {
        return Ok(None);
    }
    let out = reg_output(&[
        "query".into(), REG_KEY.into(), "/v".into(), name.into(), "/reg:64".into()
    ])?;
    if !out.status.success() {
        if out.status.code() == Some(1) { return Ok(None); }
        return fail(format!("レジストリ値を確認できません: {name}"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 3 && fields[0].eq_ignore_ascii_case(name) {
            return Ok(Some(fields[2..].join(" ")));
        }
    }
    Ok(None)
}

#[cfg(windows)]
fn set_value(name: &str, kind: &str, value: &str) -> Result<()> {
    let out = reg_output(&[
        "add".into(), REG_KEY.into(), "/v".into(), name.into(),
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
    if query_key()?.is_none() { return Ok(None); }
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
        set_value(name, "REG_SZ", value)?;
    }
    set_value("UninstallString", "REG_SZ", &format!("\"{exe}\" uninstall"))?;
    set_value("QuietUninstallString", "REG_SZ", &format!("\"{exe}\" uninstall --silent"))?;
    set_value("NoModify", "REG_DWORD", "1")?;
    Ok(())
}

#[cfg(windows)]
fn unregister() -> Result<()> {
    if query_key()?.is_none() { return Ok(()); }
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
            if !meta.is_dir() {
                return fail("Setup の配置先が通常のディレクトリではありません。");
            }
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
                if !meta.is_file() {
                    return fail("Setup の配置先がファイルではありません。");
                }
                if fs::read(&dest)? == bytes {
                    break;
                }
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

struct TempPayload(PathBuf);
impl Drop for TempPayload {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stage_payload() -> Result<(TempPayload, PathBuf)> {
    let base = std::env::temp_dir();
    let mut root = base.join(format!("debcli-setup-{}-{}", std::process::id(), now_stamp()));
    let mut suffix = 0u32;
    while root.exists() {
        suffix += 1;
        root = base.join(format!("debcli-setup-{}-{}-{suffix}", std::process::id(), now_stamp()));
    }
    fs::create_dir(&root)?;
    let guard = TempPayload(root.clone());
    for (relative, bytes) in PAYLOAD {
        let path = root.join(relative);
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        fs::write(path, bytes)?;
    }
    Ok((guard, root))
}

#[cfg(windows)]
fn run_powershell(action: &str) -> Result<()> {
    let (_guard, root) = stage_payload()?;
    let script = if action == "uninstall" { root.join("uninstall.ps1") } else { root.join("install.ps1") };
    let system_root = std::env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::other("SystemRoot がありません。"))?;
    let powershell = PathBuf::from(system_root)
        .join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let mut command = Command::new(powershell);
    command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File"])
        .arg(script);
    if action != "uninstall" {
        command.args(["-SkipScoop", "-NoCompletionHint"]);
    }
    let status = command.status()?;
    if !status.success() {
        return fail(format!("debcli の {action} 処理に失敗しました (終了コード: {}).", status.code().unwrap_or(-1)));
    }
    Ok(())
}

#[cfg(windows)]
fn status() -> Result<()> {
    if let Some(version) = query_value("DisplayVersion")? {
        println!("debcli: installed ({version})");
    } else {
        let exe = local_app_data()?.join("Programs").join("debcli").join("bin").join("debcli.exe");
        if exe.is_file() {
            let out = Command::new(exe).arg("--version").output()?;
            println!("debcli: files present, no Setup registration ({})", String::from_utf8_lossy(&out.stdout).trim());
        } else {
            println!("debcli: not installed");
        }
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

    if action == "uninstall" {
        run_powershell("uninstall")?;
        unregister()?;
        println!("debcli を削除しました。バックアップと Setup 本体は保持されています。");
    } else {
        let setup = persist_setup()?;
        run_powershell(action)?;
        let install_root = local_app_data()?.join("Programs").join("debcli");
        register(&setup, &install_root)?;
        println!("debcli {VERSION} の導入が完了しました。新しい PowerShell を起動してください。");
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
    fn staged_payload_is_complete_and_cleaned_up() {
        let (guard, root) = stage_payload().unwrap();
        for (relative, expected) in PAYLOAD {
            assert_eq!(fs::read(root.join(relative)).unwrap(), expected);
        }
        let staged = root.clone();
        drop(guard);
        assert!(!staged.exists());
    }

    #[test]
    fn invalid_versions_are_rejected() {
        assert!(parse_version("0.1").is_err());
        assert!(parse_version("0.1.0.1").is_err());
        assert!(parse_version("v0.1.0").is_err());
        assert!(parse_version("0.x.0").is_err());
    }
}
