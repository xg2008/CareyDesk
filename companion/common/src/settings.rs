//! Check for the native shell without starting or replacing it.
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetShellWindow, GetWindowThreadProcessId};

pub fn explorer_shell() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), &mut pid) };
    pid != 0 && crate::proc::exe_name(pid).is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

pub fn explorer_ready() -> bool {
    let tray: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    explorer_shell() && !unsafe { FindWindowW(tray.as_ptr(), std::ptr::null()) }.is_null()
}

pub fn open(uri: &str) {
    if matches!(uri, "ms-settings:display" | "ms-settings:personalization") {
        let _ = std::process::Command::new(crate::launch::system_program("explorer.exe")).arg(uri).spawn();
    }
}
