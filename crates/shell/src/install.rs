//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, tools, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CareyDesk";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
pub fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\CareyDesk")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\CareyDesk.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("CareyDesk.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
        for name in tools::COMPANIONS.iter().chain(tools::NOTICES) {
            if let Some(tool) = tools::tool_path(name) {
                let dest = home().join("tools");
                std::fs::create_dir_all(&dest).map_err(wrong)?;
                std::fs::copy(tool, dest.join(name)).map_err(wrong)?;
            }
        }
    }
    tools::sync_shell_verbs(Some(&to), tools::tool_path("CareyDisk.exe").is_some())?;
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", smooth_core::DISPLAY_VERSION),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = installation().join("CareyDesk.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", smooth_core::DISPLAY_VERSION);
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

fn installation() -> PathBuf {
    util::reg_text(HKEY_CURRENT_USER, REMOVE, "InstallLocation").map(PathBuf::from).filter(|p| p.is_absolute() && p.parent().is_some()).unwrap_or_else(home)
}

pub fn start_uninstall(clean: bool) -> Done {
    if !installed_copy(&installation()) {
        return Err(wrong("请从已安装的 CareyDesk 中卸载。"));
    }
    Command::new(exe()).arg(if clean { "--uninstall-clean" } else { "--uninstall-now" }).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    Ok(())
}

fn installed_copy(dir: &Path) -> bool {
    dir.is_absolute() && dir.parent().is_some() && exe().canonicalize().is_ok_and(|me| dir.join("CareyDesk.exe").canonicalize().is_ok_and(|file| file == me))
}

// The setup program allows a shared custom directory. Only remove our payload
// there. Never recursively delete a directory selected from the registry.
fn remove_payload(dir: &Path) -> std::io::Result<std::process::Child> {
    for name in ["tools", "tools.new", "tools.old"] {
        let path = dir.join(name);
        if path.symlink_metadata().is_ok_and(|m| {
            use std::os::windows::fs::MetadataExt;
            m.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        }) {
            continue;
        }
        crate::arroxy::cleanup(&path)?;
        if tools::COMPANIONS.iter().any(|tool| path.join(tool).is_file()) {
            for file in tools::COMPANIONS.iter().chain(tools::NOTICES) {
                if let Err(e) = std::fs::remove_file(path.join(file)) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        return Err(e);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir(path);
    }
    for name in tools::COMPANIONS {
        let _ = std::fs::remove_file(dir.join(name));
    }
    for name in ["careydesk.ico", "careydock_crown.ico", "workbench_w.ico", "mediadock_m.ico"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    if dir == home() || dir.file_name().is_some_and(|s| s.eq_ignore_ascii_case("CareyDesk")) {
        for name in ["LICENSE", "README.md"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    // Use literal paths, never interpolate user-controlled paths in commands.
    // The shell, taskbar guard and updater can all hold executable handles.
    let script = r#"
$dir = $env:CAREY_REMOVE_DIR
for ($i = 0; $i -lt 120; $i++) {
    Start-Sleep -Milliseconds 250
    try {
        foreach ($name in 'CareyDesk.new.exe','CareyDesk.old.exe','CareyDesk.exe') {
            [IO.File]::Delete([IO.Path]::Combine($dir, $name))
        }
        break
    } catch {}
}
try { [IO.Directory]::Delete($dir, $false) } catch {}
"#;
    let root = std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?;
    Command::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("CAREY_REMOVE_DIR", dir)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
}

fn clear_profile(dir: &Path) {
    // The same parent can also hold build outputs and unrelated user files.
    for file in [
        "config.toml",
        "config.broken.toml",
        crate::sync::PREFS,
        crate::sync::SECRET,
        "todos.json",
        "events.json",
        "stash.json",
        "screen.json",
        "timer.json",
        "update.json",
        "claude.json",
        "claude-line.txt",
        "crash.txt",
        "ai-folders.json",
        "clash-anchor.json",
        "ui-bridge.json",
    ] {
        let _ = std::fs::remove_file(dir.join(file));
    }
    for name in ["stash", "calendars", "lyrics_cache"] {
        let _ = std::fs::remove_dir_all(dir.join(name));
    }
    let _ = std::fs::remove_dir(dir);
}

fn remove_shortcuts() {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let _ = std::fs::remove_file(shortcut());
    for id in [FOLDERID_Desktop, FOLDERID_Programs] {
        let Ok(p) = (unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }) else { continue };
        let base = PathBuf::from(util::take(p));
        if !base.is_absolute() {
            continue;
        }
        let _ = std::fs::remove_file(base.join("CareyDesk.lnk"));
        if id == FOLDERID_Programs {
            let group = base.join("CareyDesk");
            for name in ["CareyDesk.lnk", "恢复 Windows 原生任务栏.lnk", "卸载 CareyDesk.lnk"] {
                let _ = std::fs::remove_file(group.join(name));
            }
            let _ = std::fs::remove_dir(group);
        }
    }
}

// Setup runs this from the staged payload, so old installations need no new switches.
pub fn prepare_upgrade(dir: &Path) -> Done {
    let installed = dir.join("CareyDesk.exe");
    if !dir.is_absolute() || !installed.is_file() || installed.canonicalize().map_err(wrong)? != installation().join("CareyDesk.exe").canonicalize().map_err(wrong)? {
        return Err(wrong("安装路径不匹配。"));
    }
    stop_installed(dir)
}

pub fn tools_enabled() -> bool {
    !installed_copy(&installation()) || util::reg_text(HKEY_CURRENT_USER, REMOVE, "InstallTools").as_deref() != Some("0")
}

pub fn sync_photo() -> Done {
    if !installed_copy(&installation()) {
        return Err(wrong("安装路径不匹配。"));
    }
    tools::sync_shell_verbs(Some(&exe()), tools_enabled())?;
    if !tools_enabled() {
        return Ok(());
    }
    let cfg = crate::app::load_config();
    tools::sync_photo_viewer_default(cfg.tools.photo_viewer_default).map_err(wrong)
}

fn stop_installed(dir: &Path) -> Done {
    if let Some(pid) = crate::win::call_for(Call::Quit, Some(&dir.join("CareyDesk.exe"))) {
        if !crate::guard::ended(pid, Duration::from_secs(15)) {
            return Err(wrong("CareyDesk 仍在运行。"));
        }
    }
    tools::stop_companion_tools(dir);
    Ok(())
}

pub fn uninstall(ask: bool, clean: bool) -> Done {
    let dir = installation();
    if !installed_copy(&dir) {
        return Err(wrong("请从已安装的 CareyDesk 中卸载。"));
    }
    if ask {
        let message = w!("确认卸载 CareyDesk 吗？\n\n将退出主程序和伴生工具，恢复 Windows 原生任务栏及看图器关联，移除自启、快捷方式和安装文件。\n\n保留个人配置、待办与剪贴板数据。");
        if unsafe { carey_native::message(std::ptr::null_mut(),message.0,w!("卸载 CareyDesk").0,MB_YESNO.0) } != IDYES.0 {
            return Ok(());
        }
    }
    stop_installed(&dir)?;
    if !crate::cursors::restore() {
        return Err(wrong("系统光标暂未恢复，请重试卸载。"));
    }
    taskbar::restore();
    crate::careydesk::set_system_ime_bar_hidden(false);
    tools::sync_shell_verbs(None, false)?;
    tools::restore_photo_viewer_default().map_err(wrong)?;
    let _ = claude_undo();
    set_autostart(false)?;
    remove_shortcuts();
    if clean && std::env::var_os("SMOOTH_HOME").is_none() {
        for var in ["LOCALAPPDATA", "APPDATA"] {
            let data = folder(var, APP);
            if data.is_absolute() {
                clear_profile(&data);
            }
        }
    }
    remove_payload(&dir).map_err(wrong)?;
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_is_limited_to_the_test_payload_and_selected_data() {
        let root = std::env::temp_dir().join(format!("CareyDesk removal [{}]", std::process::id()));
        let install = root.join("Programs").join("CareyDesk");
        let profile = root.join("data");
        std::fs::create_dir_all(install.join("tools")).unwrap();
        std::fs::create_dir_all(profile.join("stash")).unwrap();
        for path in [
            install.join("CareyDesk.exe"),
            install.join("tools/CareyPhoto.exe"),
            install.join("tools/Argus.exe"),
            install.join("tools/Arroxy.exe"),
            profile.join("todos.json"),
            profile.join("stash/picture.png"),
            profile.join("config.toml"),
            profile.join(crate::sync::PREFS),
            profile.join(crate::sync::SECRET),
            profile.join("unrelated"),
        ] {
            std::fs::write(path, b"test").unwrap();
        }
        assert!(!installed_copy(&install));
        assert!(remove_payload(&install).unwrap().wait().unwrap().success());
        assert!(!install.exists());
        assert!(profile.join("todos.json").exists() && profile.join("stash/picture.png").exists());
        clear_profile(&profile);
        assert_eq!(std::fs::read_dir(&profile).unwrap().count(), 1);
        assert!(profile.join("unrelated").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        carey_native::message(std::ptr::null_mut(), HSTRING::from(e.message()).as_ptr(), w!("CareyDesk").0, MB_OK.0);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}
