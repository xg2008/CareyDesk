//! Launch companion programs with the caller's token.
use std::process::Command;
use std::os::windows::process::CommandExt;
use std::path::Path;
/// The Windows folder as Windows itself reports it: the environment of an elevated process comes from whoever
/// started it, so %SystemRoot% / %ProgramFiles% cannot be trusted to name the system folders.
pub fn windows_dir() -> String {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        let n = unsafe { windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() { return r"C:\Windows".into(); }
        String::from_utf16_lossy(&buf[..n])
    }).clone()
}

pub fn system32_dir() -> String {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() { return format!(r"{}\System32", windows_dir()); }
        String::from_utf16_lossy(&buf[..n])
    }).clone()
}

pub fn syswow64_dir() -> Option<String> {
    static DIR: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemWow64DirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
    }).clone()
}

fn known_folder_opt(id: &windows_sys::core::GUID) -> Option<String> {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    let mut p: *mut u16 = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) } != 0 || p.is_null() {
        return None;
    }
    let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    unsafe { CoTaskMemFree(p as *mut _) };
    Some(s)
}

pub(super) fn known_folder(id: &windows_sys::core::GUID, fallback: &str) -> String {
    known_folder_opt(id).unwrap_or_else(|| fallback.into())
}

pub fn program_files_dir() -> String {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| known_folder(&FOLDERID_ProgramFiles, r"C:\Program Files")).clone()
}

pub fn program_files_x86_dir() -> Option<String> {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFilesX86;
    static DIR: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| known_folder_opt(&FOLDERID_ProgramFilesX86)).clone()
}

/// `%ProgramData%` as Windows reports it, not as the launcher environment says.
pub fn program_data_dir() -> String {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramData;
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| known_folder(&FOLDERID_ProgramData, r"C:\ProgramData")).clone()
}

/// The user's Desktop folder, also when it was moved: OneDrive's backup moves it to `OneDrive\Desktop`. Empty: unknown.
pub fn desktop_dir() -> String { known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop, "") }

/// The user's Downloads folder, also when it was moved to another drive. Empty: unknown.
pub fn downloads_dir() -> String { known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads, "") }

/// The full path of a Windows tool for a caller that may run elevated: CreateProcess searches the caller's own
/// folder first, so a `reg.exe` dropped next to the installer or the bar would run instead of the real one.
/// A name that already carries a path is left alone.
pub fn system_program(prog: &str) -> String {
    system_program_with(prog, windows_dir, system32_dir, program_files_dir)
}

/// The folders are passed in (and only asked for when a name needs them) so the rule can be tested without Windows.
pub(super) fn system_program_with(prog: &str, windows: impl FnOnce() -> String, system32: impl FnOnce() -> String, programs: impl FnOnce() -> String) -> String {
    if prog.contains(['\\', '/', ':']) {
        return prog.to_string();
    }
    let name = if Path::new(prog).extension().is_some() { prog.to_string() } else { format!("{prog}.exe") };
    if name.eq_ignore_ascii_case("explorer.exe") {
        // the shell itself sits in the Windows folder, not in System32
        format!(r"{}\explorer.exe", windows())
    } else if name.eq_ignore_ascii_case("regedit.exe") {
        // Registry Editor sits in the Windows folder, not in System32
        format!(r"{}\regedit.exe", windows())
    } else if name.eq_ignore_ascii_case("powershell.exe") {
        format!(r"{}\WindowsPowerShell\v1.0\powershell.exe", system32())
    } else if name.eq_ignore_ascii_case("pwsh.exe") {
        // PowerShell 7 has its own folder; there is no System32 copy
        format!(r"{}\PowerShell\7\pwsh.exe", programs())
    } else {
        format!(r"{}\{name}", system32())
    }
}

pub(super) fn explorer_select_arg(path: &str) -> Option<String> {
    let clean: String = path.chars().filter(|&c| c != '"').collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return None;
    }
    let trimmed = clean.trim_end_matches('\\');
    let bare = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed).as_bytes();
    if bare.len() == 2 && bare[0].is_ascii_alphabetic() && bare[1] == b':' && clean.ends_with('\\') {
        Some(format!("/select,{trimmed}\\"))
    } else if trimmed.is_empty() {
        Some("/select,\\".into())
    } else {
        Some(format!("/select,\"{trimmed}\""))
    }
}

/// Windows doubles backslashes before a literal quote or the closing quote of an argument.
pub fn quoted_arg(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        out.extend(std::iter::repeat_n('\\', if c == '"' { 2 * slashes + 1 } else { slashes }));
        out.push(c);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', 2 * slashes));
    out.push('"');
    out
}

pub fn args() -> impl Iterator<Item = String> {
    std::env::args_os().map(|arg| arg.to_string_lossy().into_owned())
}

pub fn executable_args(exe: &Path, args: &[&str]) -> bool {
    Command::new(exe).args(args).spawn().is_ok()
}

pub fn explorer_select(path: &str) -> bool {
    explorer_select_arg(path).is_some_and(|arg| {
        Command::new(system_program("explorer.exe")).raw_arg(arg).spawn().is_ok()
    })
}
