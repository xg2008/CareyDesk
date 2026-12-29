//! Per-user companion applications. Protected Windows choices are read-only.
use crate::util::{reg_set_text, text};
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Diagnostics::ToolHelp::*, Registry::*, Threading::*};
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};

pub const PHOTO_EXTS: &[&str] = &["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"];
pub const NOTICES: &[&str] = &["LICENSE-APACHE", "LICENSE-MIT", "THIRD_PARTY_NOTICES.md"];
pub const COMPANIONS: &[&str] = &["CareyFiles.exe", "CareyPhoto.exe", "CareyTaskMgr.exe", "CareyDisk.exe", "CareyClean.exe"];

pub fn is_image_path(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x| PHOTO_EXTS.iter().any(|ext| x.eq_ignore_ascii_case(ext)))
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    if Path::new(name).file_name()? != name {
        return None;
    }
    [dir.join("tools").join(name), dir.join(name)].into_iter().find(|p| p.is_file())
}
pub fn tool_path(name: &str) -> Option<PathBuf> {
    find(std::env::current_exe().ok()?.parent()?, name)
}
fn launch(name: &str, path: Option<&Path>) -> bool {
    tool_path(name).is_some_and(|p| Command::new(p).args(path).spawn().is_ok())
}
fn system(name: &str, path: Option<&Path>) -> bool {
    std::env::var_os("SystemRoot").is_some_and(|root| Command::new(PathBuf::from(root).join(name)).args(path).spawn().is_ok())
}
pub fn launch_files(path: Option<&Path>) -> bool {
    launch("CareyFiles.exe", path) || system("explorer.exe", path)
}
pub fn launch_task_manager() -> bool {
    launch("CareyTaskMgr.exe", None) || system(r"System32\taskmgr.exe", None)
}
pub fn launch_photo_viewer(path: &Path) -> bool {
    if launch("CareyPhoto.exe", Some(path)) {
        return true;
    }
    // ShellExecuteEx lets us suppress error dialogs when no handler exists.
    let file = HSTRING::from(path.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}
pub fn launch_disk_analyzer(path: Option<&Path>) -> bool {
    launch("CareyDisk.exe", path) || system("explorer.exe", path.or(Some(Path::new("ms-settings:storagesense"))))
}
pub fn open_photo_viewer() -> bool {
    launch("CareyPhoto.exe", None)
}
fn maintenance_command(clean: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(clean);
    command.arg("--tools").creation_flags(CREATE_NO_WINDOW.0);
    command
}
pub fn launch_disk_cleaner() -> bool {
    let Some(clean) = tool_path("CareyClean.exe") else { return launch_disk_analyzer(None) };
    maintenance_command(&clean).spawn().is_ok()
}

#[test]
fn cleaner_opens_the_maintenance_window_without_starting_a_scan() {
    let cmd = maintenance_command(Path::new("CareyClean.exe"));
    assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["--tools"]);
}

const PROG: &str = "CareyDeskPhoto";
const CLASS: &str = r"Software\Classes\CareyDeskPhoto";
const APP: &str = r"Software\Classes\Applications\CareyPhoto.exe";
const CAPS: &str = r"Software\CareyDesk\PhotoView\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";
const BACKUP: &str = r"Software\CareyDesk\AssocBackup";
const CHOICES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";

type ResultWin<T> = windows::core::Result<T>;

fn absent(e: WIN32_ERROR) -> bool {
    matches!(e, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}
fn remove(e: WIN32_ERROR) -> ResultWin<()> {
    if absent(e) {
        Ok(())
    } else {
        e.ok()
    }
}
fn unlocked(root: HKEY, ext: &str) -> bool {
    let choice = HSTRING::from(format!(r"{CHOICES}\.{ext}\UserChoice"));
    unsafe {
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(root, &choice, None, KEY_QUERY_VALUE, &mut key);
        if status.is_ok() {
            let _ = RegCloseKey(key);
        }
        // An access error must never be interpreted as permission to replace a default.
        absent(status)
    }
}

// Preserve both the original value type and the unexpanded bytes. A missing
// value has its own encoding, distinct from an empty string.
fn raw(root: HKEY, path: &str) -> ResultWin<Option<(u32, Vec<u8>)>> {
    let path = HSTRING::from(path);
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0;
    unsafe {
        let flags = RRF_RT_ANY | RRF_NOEXPAND;
        let status = RegGetValueW(root, &path, None, flags, Some(&mut kind), None, Some(&mut len));
        if absent(status) {
            return Ok(None);
        }
        status.ok()?;
        let mut data = vec![0u8; len as usize];
        RegGetValueW(root, &path, None, flags, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut len)).ok()?;
        data.truncate(len as usize);
        Ok(Some((kind.0, data)))
    }
}
fn put(root: HKEY, path: &str, kind: u32, data: &[u8]) -> ResultWin<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), None, kind, Some(data.as_ptr().cast()), data.len() as u32).ok() }
}
// Never remove a shared key while it still has other applications' values.
fn prune_empty(root: HKEY, path: &str) {
    let path = HSTRING::from(path);
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, &path, None, KEY_READ, &mut key).is_err() {
            return;
        }
        let (mut subkeys, mut values) = (0, 0);
        let status = RegQueryInfoKeyW(key, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None);
        let _ = RegCloseKey(key);
        if status.is_ok() && subkeys == 0 && values == 0 {
            let _ = RegDeleteKeyW(root, &path);
        }
    }
}

fn association(root: HKEY, ext: &str, enable: bool) -> ResultWin<()> {
    let class = format!(r"Software\Classes\.{ext}");
    let open = format!(r"{class}\OpenWithProgids");
    let backup = format!(r"{BACKUP}\.{ext}");
    let saved = raw(root, &backup)?;
    if enable {
        reg_set_text(root, &open, PROG, "")?;
        if !unlocked(root, ext) {
            return Ok(());
        }
        if saved.is_none() {
            let mut original = Vec::new();
            if let Some((kind, bytes)) = raw(root, &class)? {
                original.extend(kind.to_le_bytes());
                original.extend(bytes);
            }
            put(root, &backup, REG_BINARY.0, &original)?;
        }
        reg_set_text(root, &class, "", PROG)?;
    } else {
        if let Some((kind, data)) = saved {
            // Keep a newer explicit change by another application.
            let current = raw(root, &class)?;
            let ours: Vec<u8> = PROG.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            if current == Some((REG_SZ.0, ours)) {
                if kind != REG_BINARY.0 || (1..4).contains(&data.len()) {
                    return Err(ERROR_INVALID_DATA.into());
                }
                if data.is_empty() {
                    remove(unsafe { RegDeleteKeyValueW(root, &HSTRING::from(&class), None) })?;
                } else {
                    put(root, &class, u32::from_le_bytes(data[..4].try_into().unwrap()), &data[4..])?;
                }
            }
            remove(unsafe { RegDeleteTreeW(root, &HSTRING::from(backup)) })?;
        }
        let removed = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(&open), &HSTRING::from(PROG)) };
        remove(removed)?;
        if removed.is_ok() {
            prune_empty(root, &open);
            prune_empty(root, &class);
        }
    }
    Ok(())
}

fn register(root: HKEY, viewer: Option<&Path>) -> ResultWin<()> {
    if let Some(exe) = viewer {
        let name = "CareyDesk 秒开看图器";
        let icon = format!("\"{}\",0", exe.display());
        let command = format!("\"{}\" \"%1\"", exe.display());
        for base in [CLASS, APP] {
            reg_set_text(root, base, "", name)?;
            reg_set_text(root, &format!(r"{base}\DefaultIcon"), "", &icon)?;
            reg_set_text(root, &format!(r"{base}\shell\open\command"), "", &command)?;
        }
        reg_set_text(root, CLASS, "FriendlyTypeName", name)?;
        reg_set_text(root, APP, "FriendlyAppName", name)?;
        for base in [&format!(r"{CLASS}\Application")[..], CAPS] {
            reg_set_text(root, base, "ApplicationName", name)?;
            reg_set_text(root, base, "ApplicationDescription", "查看本地图片")?;
            reg_set_text(root, base, "ApplicationIcon", &icon)?;
        }
        reg_set_text(root, REGISTERED, PROG, CAPS)?;
        for ext in PHOTO_EXTS {
            reg_set_text(root, &format!(r"{APP}\SupportedTypes"), &format!(".{ext}"), "")?;
            reg_set_text(root, &format!(r"{CAPS}\FileAssociations"), &format!(".{ext}"), PROG)?;
            association(root, ext, true)?;
        }
    } else {
        // Keep backups and the handler available for retry if any restore failed.
        let mut failure = None;
        for ext in PHOTO_EXTS {
            if let Err(e) = association(root, ext, false) {
                failure = Some(e);
            }
        }
        if let Some(e) = failure {
            return Err(e);
        }
        remove(unsafe { RegDeleteKeyValueW(root, &HSTRING::from(REGISTERED), &HSTRING::from(PROG)) })?;
        for key in [CLASS, APP, r"Software\CareyDesk\PhotoView", BACKUP] {
            remove(unsafe { RegDeleteTreeW(root, &HSTRING::from(key)) })?;
        }
        prune_empty(root, r"Software\CareyDesk");
    }
    Ok(())
}

const FORMATS: &[&str] = &["png", "jpg", "webp", "ico", "bmp", "pdf"];
const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "ico", "gif"];

/// Only our verb trees belong to us. Keep sibling verbs and file associations intact.
fn shell_verbs(root: HKEY, exe: Option<&Path>, companions: bool) -> ResultWin<()> {
    let verb = |location: &str, name: &str, title: &str, args: &str, entries: &[(&str, String)]| -> ResultWin<()> {
        let key = format!(r"Software\Classes\{location}\shell\CareyDesk{name}");
        let Some(path) = exe else {
            return remove(unsafe { RegDeleteTreeW(root, &HSTRING::from(key)) });
        };
        if !companions && matches!(name, "Disk" | "Clean") {
            return remove(unsafe { RegDeleteTreeW(root, &HSTRING::from(key)) });
        }
        let command = |base: &str, args: &str| reg_set_text(root, &format!(r"{base}\command"), "", &format!(r#""{}" {args}"#, path.display()));
        reg_set_text(root, &key, "MUIVerb", title)?;
        if entries.is_empty() {
            command(&key, args)?;
        } else {
            reg_set_text(root, &key, "SubCommands", "")?;
            for (n, (label, flags)) in entries.iter().enumerate() {
                let child = format!(r"{key}\shell\{n:02}");
                reg_set_text(root, &child, "MUIVerb", label)?;
                command(&child, flags)?;
            }
        }
        Ok(())
    };
    let labels: Vec<_> = FORMATS.iter().map(|ext| format!("转为 {}", ext.to_uppercase())).collect();
    let targets: Vec<_> = labels.iter().zip(FORMATS).map(|(label, ext)| (label.as_str(), format!(r#"--convert-image {ext} "%1""#))).collect();
    for ext in IMAGE_TYPES {
        verb(&format!(r"SystemFileAssociations\.{ext}"), "Convert", "CareyDesk 转换格式", "", &targets)?;
    }
    verb(r"Directory\Background", "Fences", "新建项目分区", "--fences-new", &[])?;
    for location in ["Directory", "Drive"] {
        // A quoted volume root ending in '\' would escape the closing quote.
        let path = if location == "Drive" { r#""%1.""# } else { r#""%1""# };
        verb(location, "Disk", "CareyDesk 磁盘分析（CareyDisk）", &format!("--disk {path}"), &[])?;
        verb(location, "Clean", "CareyDesk 磁盘维护（CareyClean）", &format!("--clean {path}"), &[])?;
    }
    Ok(())
}

pub fn sync_shell_verbs(exe: Option<&Path>, companions: bool) -> ResultWin<()> {
    shell_verbs(HKEY_CURRENT_USER, exe, companions)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

pub fn disk_action(dir: &Path, clean: bool) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if clean {
        return tool_path("CareyClean.exe").is_some_and(|exe| maintenance_command(&exe).arg(dir).spawn().is_ok());
    }
    let Some(drive) = dir.to_str().and_then(|p| p.get(..2)).filter(|d| d.ends_with(':') && d.as_bytes()[0].is_ascii_alphabetic()) else { return false };
    launch_disk_analyzer(Some(Path::new(drive)))
}

pub fn sync_photo_viewer_default(enabled: bool) -> Result<(), String> {
    let exe = tool_path("CareyPhoto.exe");
    if enabled && exe.is_none() {
        return Ok(());
    }
    let result = register(HKEY_CURRENT_USER, if enabled { exe.as_deref() } else { None });
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    result.map_err(|e| e.to_string())
}
pub fn restore_photo_viewer_default() -> Result<(), String> {
    sync_photo_viewer_default(false)
}

fn companion(dir: &Path, path: &Path) -> bool {
    let parent = path.parent();
    (parent == Some(dir) || parent == Some(dir.join("tools").as_path())) && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| COMPANIONS.iter().any(|f| f.eq_ignore_ascii_case(n)))
}

pub fn stop_companion_tools(install_dir: &Path) {
    let Ok(dir) = install_dir.canonicalize() else { return };
    unsafe extern "system" fn request_close(h: HWND, pid: LPARAM) -> windows::core::BOOL {
        if crate::wins::pid(h) == pid.0 as u32 {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        true.into()
    }
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            let name = text(&entry.szExeFile);
            if COMPANIONS.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
                // Hold the same handle from image verification through termination.
                if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) {
                    let mut buf = [0u16; 4096];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() && Path::new(&text(&buf)).canonicalize().is_ok_and(|path| companion(&dir, &path)) {
                        let _ = EnumWindows(Some(request_close), LPARAM(pid as isize));
                        if WaitForSingleObject(p, 1500) == WAIT_TIMEOUT {
                            let _ = TerminateProcess(p, 0);
                            WaitForSingleObject(p, 1500);
                        }
                    }
                    let _ = CloseHandle(p);
                }
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::reg_text;

    #[test]
    fn images_and_companions_are_exact_matches() {
        for ext in PHOTO_EXTS {
            assert!(is_image_path(Path::new(&format!("照片.{}", ext.to_uppercase()))));
        }
        for bad in ["", "jpg", "pic.png.exe", "a.jpeg2", "x.svg"] {
            assert!(!is_image_path(Path::new(bad)));
        }
        let dir = Path::new(r"D:\App");
        assert!(companion(dir, Path::new(r"D:\App\tools\careyphoto.EXE")));
        assert!(!companion(dir, Path::new(r"D:\App2\CareyFiles.exe")));
        assert!(!companion(dir, Path::new(r"D:\App\other\CareyFiles.exe")));
        assert!(!companion(dir, Path::new(r"D:\App\CareyClash.exe")));
    }

    #[test]
    fn executable_lookup_prefers_tools_and_rejects_paths() {
        let dir = std::env::temp_dir().join(format!("CareyDesk-lookup-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        let name = "CareyFiles.exe";
        assert!(find(&dir, name).is_none());
        std::fs::write(dir.join(name), b"legacy").unwrap();
        assert_eq!(find(&dir, name), Some(dir.join(name)));
        std::fs::write(dir.join("tools").join(name), b"new").unwrap();
        assert_eq!(find(&dir, name), Some(dir.join("tools").join(name)));
        assert!(find(&dir, r"tools\CareyFiles.exe").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn round_trip_under_private_test_key() -> ResultWin<()> {
        let key = HSTRING::from(format!(r"Software\CareyDesk-Test-{}", std::process::id()));
        let mut root = HKEY::default();
        unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, &key, None, None, REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut root, None).ok()?;
        }
        let test = || -> ResultWin<()> {
            let base = r"Software\Classes";
            let exe = Path::new(r"D:\Test tools\CareyDesk.exe");
            let sibling = format!(r"{base}\Drive\shell\Other");
            reg_set_text(root, &sibling, "", "keep")?;
            for _ in 0..2 {
                shell_verbs(root, Some(exe), true)?;
            }
            let mut commands = vec![];
            for ext in IMAGE_TYPES {
                for (i, fmt) in FORMATS.iter().enumerate() {
                    commands.push((format!(r"SystemFileAssociations\.{ext}\shell\CareyDeskConvert\shell\{i:02}"), format!(r#"--convert-image {fmt} "%1""#)));
                }
            }
            commands.push((r"Directory\Background\shell\CareyDeskFences".into(), "--fences-new".into()));
            assert_eq!(reg_text(root, r"Software\Classes\Directory\Background\shell\CareyDeskFences", "MUIVerb").as_deref(), Some("新建项目分区"));
            for kind in ["Drive", "Directory"] {
                for name in ["Disk", "Clean"] {
                    commands.push((format!(r"{kind}\shell\CareyDesk{name}"), format!("--{} ", name.to_lowercase())));
                }
            }
            for (key, args) in &commands {
                let value = reg_text(root, &format!(r"{base}\{key}\command"), "").unwrap();
                assert!(value.starts_with(&format!(r#""{}" {args}"#, exe.display())));
            }
            for _ in 0..2 {
                shell_verbs(root, None, false)?;
            }
            for (key, _) in commands {
                let verb = key.split(r"\shell\0").next().unwrap();
                assert!(reg_text(root, &format!(r"{base}\{verb}"), "MUIVerb").is_none());
                assert!(reg_text(root, &format!(r"{base}\{key}\command"), "").is_none());
            }
            assert_eq!(reg_text(root, &sibling, "").as_deref(), Some("keep"));
            let jpg = r"Software\Classes\.jpg";
            let png = r"Software\Classes\.png";
            let choice = format!(r"{CHOICES}\.gif\UserChoice");
            reg_set_text(root, jpg, "", "Old.Photo")?;
            reg_set_text(root, &choice, "ProgId", "Protected")?;
            reg_set_text(root, &format!(r"{jpg}\OpenWithProgids"), "Other", "")?;
            let viewer = Path::new(r"D:\Test tools\CareyPhoto.exe");
            register(root, Some(viewer))?;
            register(root, Some(viewer))?;
            assert_eq!(reg_text(root, jpg, "").as_deref(), Some(PROG));
            assert_eq!(reg_text(root, png, "").as_deref(), Some(PROG));
            assert!(raw(root, r"Software\Classes\.gif")?.is_none());
            assert!(raw(root, &format!(r"{BACKUP}\.gif"))?.is_none());
            reg_set_text(root, r"Software\Classes\.bmp", "", "New.Photo")?;
            register(root, None)?;
            register(root, None)?;
            assert_eq!(reg_text(root, jpg, "").as_deref(), Some("Old.Photo"));
            assert_eq!(reg_text(root, r"Software\Classes\.bmp", "").as_deref(), Some("New.Photo"));
            assert_eq!(reg_text(root, &choice, "ProgId").as_deref(), Some("Protected"));
            assert!(raw(root, png)?.is_none());
            assert!(!crate::util::reg_keys(root, r"Software\Classes").contains(&".png".to_string()));
            assert!(reg_text(root, REGISTERED, PROG).is_none());
            assert!(reg_text(root, &format!(r"{jpg}\OpenWithProgids"), "Other").is_some());
            assert!(reg_text(root, &format!(r"{jpg}\OpenWithProgids"), PROG).is_none());
            assert!(raw(root, CLASS)?.is_none() && raw(root, &format!(r"{BACKUP}\.jpg"))?.is_none());
            Ok(())
        };
        let result = std::panic::catch_unwind(test);
        unsafe {
            let _ = RegCloseKey(root);
            RegDeleteTreeW(HKEY_CURRENT_USER, &key).ok()?;
        }
        result.unwrap()
    }
}
