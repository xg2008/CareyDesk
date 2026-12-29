use crate::{reg, startup::Scope};
use std::{
    fs, io,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::{Storage::FileSystem::MoveFileW, UI::Shell::FOLDERID_Startup};

pub(super) struct App {
    pub label: String,
    pub command: String,
}
fn parse_app(get: impl Fn(&str) -> Option<String>, kb: Option<u32>) -> Option<App> {
    let val = |key: &str| get(key).filter(|s| !s.trim().is_empty());
    let name = val("DisplayName")?;
    let command = val("UninstallString").or_else(|| val("QuietUninstallString")).unwrap_or_default();
    let field = |key: &str| val(key).unwrap_or_else(|| "—".into());
    let size = kb.map_or("—".into(), |n| crate::mft::human(u64::from(n) * 1024));
    Some(App {
        label: format!("{name}    {}    {}    {size}    {}", field("DisplayVersion"), field("Publisher"), field("InstallDate")),
        command,
    })
}
pub(super) fn apps() -> Vec<App> {
    let mut apps = vec![];
    for base in [r"HKCU\Software", r"HKLM\Software", r"HKLM\Software\WOW6432Node"] {
        let root = format!(r"{base}\Microsoft\Windows\CurrentVersion\Uninstall");
        for key in reg::subkeys(&root) {
            let path = format!(r"{root}\{key}");
            if reg::get_dword(&path, "SystemComponent") == Some(1) {
                continue;
            }
            if let Some(app) = parse_app(|k| reg::get_text(&path, k), reg::get_dword(&path, "EstimatedSize")) {
                apps.push(app)
            }
        }
    }
    apps.sort_by_cached_key(|a| a.label.to_lowercase());
    apps
}

// Keep the vendor's argument quoting intact. Never run through a command interpreter
// or elevate. In particular don't try C:\Program.exe for unquoted paths with spaces.
fn split_command(s: &str) -> Option<(&str, &str)> {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let (exe, args) = rest.split_once('"')?;
        return Some((exe, args.trim_start()));
    }
    let end = s
        .to_ascii_lowercase()
        .match_indices(".exe")
        .map(|(i, _)| i + 4)
        .find(|&i| s[i..].is_empty() || s[i..].starts_with(char::is_whitespace))?;
    Some((&s[..end], s[end..].trim_start()))
}
pub(super) fn launch(s: &str) -> io::Result<()> {
    let expanded = s
        .split('%')
        .enumerate()
        .map(|(i, v)| if i % 2 == 1 { std::env::var(v).unwrap_or_else(|_| format!("%{v}%")) } else { v.into() })
        .collect::<String>();
    let (exe, args) = split_command(&expanded).ok_or_else(|| io::Error::other("没有可直接启动的卸载程序"))?;
    let mut path = PathBuf::from(exe);
    if path.components().count() == 1 {
        path = PathBuf::from(crate::launch::system32_dir()).join(exe)
    }
    if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err(io::Error::other("无效的卸载路径"));
    }
    let args = if path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe"))
        && args.to_ascii_lowercase().starts_with("/i")
    {
        format!("/x{}", &args[2..])
    } else {
        args.to_string()
    };
    Command::new(path).raw_arg(args).spawn().map(|_| ())
}

const BACKUP: &str = r"HKCU\Software\CareyDesk\DisabledRun";
pub(super) enum Source {
    System,
    Run(String, u32, Vec<u8>),
    Folder(PathBuf, PathBuf),
}
pub(super) struct Startup {
    pub label: String,
    pub disabled: bool,
    pub source: Source,
}

pub(super) fn startup() -> Vec<Startup> {
    let mut list = vec![];
    for (key, disabled, system) in [
        (Scope::HkcuRun.run_path().unwrap(), false, false),
        (BACKUP.into(), true, false),
        (Scope::HklmRun.run_path().unwrap(), false, true),
        (Scope::HklmRun32.run_path().unwrap(), false, true),
    ] {
        for (name, ty, bytes) in reg::values(&key) {
            let Some(cmd) = reg::text(ty, &bytes) else { continue };
            let tag = if system {
                "系统级只读"
            } else if disabled {
                "已禁用"
            } else {
                "用户 Run"
            };
            list.push(Startup {
                label: format!("[{tag}]    {name}    {cmd}"),
                disabled,
                source: if system { Source::System } else { Source::Run(name, ty, bytes) },
            });
        }
    }
    let dir = crate::launch::known_folder(&FOLDERID_Startup, "");
    if !dir.is_empty() {
        let enabled = PathBuf::from(dir);
        let backup = enabled.with_file_name("CareyDesk.DisabledStartup");
        for (from, to, disabled) in [(&enabled, &backup, false), (&backup, &enabled, true)] {
            for entry in fs::read_dir(from).into_iter().flatten().flatten() {
                if entry.file_name().eq_ignore_ascii_case("desktop.ini") || !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let label = format!("[启动文件夹 · {}]    {}", if disabled { "已禁用" } else { "用户" }, entry.path().display());
                list.push(Startup { label, disabled, source: Source::Folder(entry.path(), to.join(entry.file_name())) });
            }
        }
    }
    list
}

fn transfer(from: &str, to: &str, name: &str, ty: u32, data: &[u8]) -> io::Result<()> {
    let matches = |key| reg::raw(key, Some(name)).is_some_and(|(t, b)| ty == t && data == b);
    if !matches(from) || reg::raw(to, Some(name)).is_some() {
        return Err(io::Error::other("启动项已变化或存在同名值，未覆盖"));
    }
    reg::set_value(to, name, ty, data).map_err(|e| io::Error::from_raw_os_error(e as i32))?;
    if !matches(to) || !matches(from) {
        return Err(io::Error::other("备份校验失败，保留原项"));
    }
    reg::delete_existing_value(from, name).map_err(|e| io::Error::from_raw_os_error(e as i32))?;
    Ok(())
}
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    fs::create_dir_all(to.parent().ok_or_else(|| io::Error::other("无效目录"))?)?;
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
impl Startup {
    pub fn toggle(&self) -> io::Result<()> {
        match &self.source {
            Source::System => Err(io::Error::other("系统级只读")),
            Source::Run(name, ty, data) => {
                let run = Scope::HkcuRun.run_path().unwrap();
                if self.disabled { transfer(BACKUP, &run, name, *ty, data) } else { transfer(&run, BACKUP, name, *ty, data) }
            }
            Source::Folder(from, to) => move_file(from, to),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_vendor_metadata_and_quoted_arguments() {
        let cmd = r#""C:\Program Files\Demo\remove.exe" /u "x y""#;
        let app = parse_app(
            |key| match key {
                "DisplayName" => Some("Demo".into()),
                "QuietUninstallString" => Some(cmd.into()),
                "InstallDate" => Some("20260601".into()),
                _ => None,
            },
            Some(2048),
        )
        .unwrap();
        assert!(app.label.contains("20260601"));
        assert_eq!(split_command(&app.command), Some((r"C:\Program Files\Demo\remove.exe", r#"/u "x y""#)));
        assert_eq!(split_command(r"C:\Program Files\Demo\remove.exe /s"), Some((r"C:\Program Files\Demo\remove.exe", "/s")));
        assert!(parse_app(|_| None, None).is_none());
    }
    #[test]
    fn reversible_run_preserves_type_bytes_and_conflicts() {
        let key = format!(r"HKCU\Software\CareyDeskTest-{}", std::process::id());
        let other = format!(r"{key}\backup");
        reg::set_str_err(&key, "demo", r"%TEMP%\demo.exe", true).unwrap();
        let (ty, data) = reg::raw(&key, Some("demo")).unwrap();
        assert_eq!(ty, 2);
        transfer(&key, &other, "demo", ty, &data).unwrap();
        assert!(reg::raw(&key, Some("demo")).is_none());
        reg::set_text(&key, "demo", "new");
        assert!(transfer(&other, &key, "demo", ty, &data).is_err());
        assert_eq!(reg::get_text(&key, "demo").unwrap(), "new");
        reg::delete_existing_value(&key, "demo").unwrap();
        transfer(&other, &key, "demo", ty, &data).unwrap();
        assert_eq!(reg::raw(&key, Some("demo")), Some((ty, data)));
        reg::delete_tree(&key).unwrap();
    }
    #[test]
    fn startup_folder_moves_without_replacing() {
        let dir = std::env::temp_dir().join(format!("carey-startup-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = dir.join("example.lnk");
        let b = dir.join("backup/example.lnk");
        fs::write(&a, "original").unwrap();
        move_file(&a, &b).unwrap();
        fs::write(&a, "new").unwrap();
        assert!(move_file(&b, &a).is_err());
        fs::remove_file(&a).unwrap();
        move_file(&b, &a).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }
}
