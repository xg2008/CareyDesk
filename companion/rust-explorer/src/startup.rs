//! rust-explorer: the command line and handing a folder to an open window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(crate) mod start_dir;
mod select;
pub(crate) use select::{drain_pending_select, on_select_msg, on_tab_select, select_row, shell_select};

/// Command line -> (folder to open, file to select there). Understands `/select,"C:\a\b.txt"` (what browsers and other
/// apps pass for "show in folder"), a plain folder, or a plain file path (its folder, file selected).
pub(super) fn start_target() -> (PathBuf, Option<String>) {
    parse_start_target_with(start_args(), &start_dir::default_start_dir())
}

fn start_args() -> impl Iterator<Item = String> { winrust_common::launch::args().skip(1) }

/// The path on the command line as it stands: whether it is a file or a folder is not asked, a disk may take long to tell.
pub(super) fn start_path() -> PathBuf { parse_start_path_with(start_args(), &start_dir::loading_start_dir()).0 }

/// The path, and whether it is to be selected in its folder.
fn parse_start_path_with(args: impl Iterator<Item = String>, default_dir: &Path) -> (PathBuf, bool) {
    let mut explicit_select = false;
    let mut rest: Vec<String> = Vec::new();
    for raw in args.filter(|arg| arg != "--new-window") {
        if !rest.is_empty() {
            let t = raw.trim().trim_matches('"');
            if !t.is_empty() {
                rest.push(t.to_string());
            }
            continue;
        }
        let mut s = raw.trim();
        loop {
            let low = s.to_ascii_lowercase();
            if let Some(after) = low
                .strip_prefix("/n,")
                .or_else(|| low.strip_prefix("/e,"))
                .or_else(|| low.strip_prefix("/separate,"))
                .or_else(|| low.strip_prefix("/reuse,"))
            {
                let cut = s.len() - after.len();
                s = s[cut..].trim_start();
                continue;
            }
            if matches!(low.as_str(), "/n" | "/e" | "/separate" | "/reuse") {
                s = "";
                break;
            }
            if low.starts_with("/select,") || low.starts_with("--select,") || low.starts_with("--select=") {
                explicit_select = true;
                s = s.get(if low.starts_with("/select,") { 8 } else { 9 }..).unwrap_or("").trim_start();
                break;
            }
            if matches!(low.as_str(), "/select" | "--select") {
                explicit_select = true;
                s = "";
                break;
            }
            if let Some(after) = low.strip_prefix("/root,") {
                let cut = s.len() - after.len();
                s = s[cut..].trim_start();
                break;
            }
            break;
        }
        let clean = s.trim_matches('"');
        if !clean.is_empty() {
            rest.push(clean.to_string());
        }
    }
    let p = normalize_launch_path(&rest.join(" "));
    if p.as_os_str().is_empty() { (default_dir.to_path_buf(), false) } else { (p, explicit_select) }
}

#[cfg(test)]
pub(super) fn parse_start_target(args: impl Iterator<Item = String>) -> (PathBuf, Option<String>) {
    parse_start_target_with(args, Path::new(start_dir::DEFAULT_DIR))
}

pub(super) fn parse_start_target_with(args: impl Iterator<Item = String>, default_dir: &Path) -> (PathBuf, Option<String>) {
    let (p, explicit_select) = parse_start_path_with(args, default_dir);
    if explicit_select {
        if let (Some(d), Some(name)) = (p.parent(), p.file_name()) {
            return (d.to_path_buf(), Some(name.to_string_lossy().into_owned()));
        }
        return (p, None);
    }
    if this_pc(&p) || is_home(&p) {
        return (p, None);
    }
    // a .zip is an archive, opened like a folder: the archive itself, not its folder with the file selected (#1788)
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && p.is_file() {
        return (p, None);
    }
    match (p.is_file(), p.parent()) {
        (true, Some(d)) => (d.to_path_buf(), p.file_name().map(|n| n.to_string_lossy().into_owned())),
        _ => (p, None),
    }
}

pub(super) fn normalize_launch_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    let without_sep = trimmed.trim_end_matches(['\\', '/']);
    if without_sep.strip_prefix(r"\\?\").unwrap_or(without_sep).as_bytes().get(1..) == Some(b":") {
        PathBuf::from(format!("{without_sep}\\"))
    } else if !without_sep.is_empty() {
        PathBuf::from(without_sep)
    } else {
        PathBuf::from(trimmed)
    }
}

pub(super) fn parse_tab(s: &str) -> Option<(PathBuf, Option<String>)> {
    let (dir, name) = s.split_once('\0')?;
    (!dir.is_empty()).then(|| (dir.into(), (!name.is_empty()).then(|| name.to_string())))
}

/// Hands `dir` to the open window as a new tab, with `name` selected there if given;
/// false = there is no open window, or it does not answer.
pub(super) fn give_selection_to_open_window(dir: &std::path::Path, name: Option<&str>) -> bool {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    let dir = dir.to_path_buf();
    let dir = if no_folder(&dir) || sh::is_portable(&dir) { dir } else { std::path::absolute(&dir).unwrap_or(dir) };
    let text = w(&format!("{}\0{}", dir.display(), name.unwrap_or_default()));
    unsafe {
        let open = FindWindowW(w("CareyFiles").as_ptr(), ptr::null());
        if open.is_null() { return false; }
        let mut pid = 0;
        GetWindowThreadProcessId(open, &mut pid);
        AllowSetForegroundWindow(pid);
        let c = COPYDATASTRUCT { dwData: TAB_MAGIC, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as *mut _ };
        let mut r = 0usize;
        SendMessageTimeoutW(open, WM_COPYDATA, 0, &c as *const _ as isize, SMTO_ABORTIFHUNG, 3000, &mut r) != 0 && r == 1
    }
}

static TRANSIENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hands this start's folder to the open window. When the shell started us as the folder's handler for
/// `SHOpenFolderAndSelectItems`, it waits ~20 s for a window of this process to call `SelectItem`: stay as a
/// stand-in until the file selection arrives, instead of exiting immediately and losing it.
pub(super) fn hand_over_start() -> bool {
    let (dir, name) = window_target();
    if !give_selection_to_open_window(&dir, name.as_deref()) { return false; }
    if name.is_none() && !no_folder(&dir) && !sh::is_portable(&dir) { wait_select(&dir); }
    true
}

fn wait_select(dir: &Path) {
    use std::sync::atomic::Ordering;
    TRANSIENT.store(true, Ordering::Relaxed);
    sh::init();
    // hidden so the shell can find our stand-in without disturbing the real window in front
    let (cls, title) = (w("STATIC"), w(""));
    let h = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, 0 as _, 0 as _, 0 as _, ptr::null()) };
    if h.is_null() { return; }
    shellwin::register_transient(h as isize, dir);
    unsafe { SetTimer(h, 1, 22_000, None); }
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while winrust_common::msg::next(&mut msg) {
        if msg.message == WM_TIMER && msg.wParam == 1 { break; }
        unsafe { DispatchMessageW(&msg); }
    }
    shellwin::revoke();
}

/// A stand-in's `SelectItem`: deliver the file to the open window, or start a window on it.
pub(super) fn on_resident_select(path: &Path, dir: &str) -> windows::core::Result<()> {
    use std::{os::windows::process::CommandExt, sync::atomic::Ordering};
    if TRANSIENT.load(Ordering::Relaxed) {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(dir));
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        give_selection_to_open_window(&parent, Some(&name));
        unsafe { PostQuitMessage(0); }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|_| windows::Win32::Foundation::E_FAIL)?;
    std::process::Command::new(exe).raw_arg(format!("/select,\"{}\"", path.display())).spawn().map_err(|_| windows::Win32::Foundation::E_FAIL)?;
    Ok(())
}
