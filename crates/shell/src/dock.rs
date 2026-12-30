//! Per-user dock commands. No shell command strings or elevated verbs.
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;

pub const TOPMOST: i32 = 0x4345;
pub const HOTKEY: i32 = 0x4344;

fn chord(text: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut parts = text.split('+').map(str::trim).peekable();
    while let Some(part) = parts.next() {
        let part = part.to_ascii_uppercase();
        if parts.peek().is_none() && mods.0 != 0 {
            let vk = match part.as_str() {
                "`" => VK_OEM_3.0,
                "SPACE" => VK_SPACE.0,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
                s => VK_F1.0 + s.strip_prefix('F')?.parse::<u16>().ok().filter(|n| (1..=24).contains(n))? - 1,
            };
            return Some((mods, vk.into()));
        }
        mods |= match part.as_str() {
            "CTRL" => MOD_CONTROL,
            "ALT" => MOD_ALT,
            "SHIFT" => MOD_SHIFT,
            "WIN" => MOD_WIN,
            _ => return None,
        };
    }
    None
}

pub fn bind(host: isize, key: Option<&str>) -> bool {
    bind_key(host, HOTKEY, key)
}
pub fn bind_key(host: isize, id: i32, key: Option<&str>) -> bool {
    let hwnd = Some(HWND(host as _));
    unsafe {
        let _ = UnregisterHotKey(hwnd, id);
    }
    let Some(key) = key else { return true };
    chord(key).is_some_and(|(mods, vk)| unsafe { RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk).is_ok() })
}
pub fn valid(key: &str) -> bool {
    chord(key).is_some()
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Bin {
    pub count: u64,
    pub bytes: u64,
}
pub fn recycle(link: crate::jobs::Link) {
    smooth_platform::util::thread("bin", move || {
        let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as _, ..Default::default() };
        let result = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok().map(|_| Bin { count: info.i64NumItems as u64, bytes: info.i64Size as u64 });
        link.send(crate::jobs::Msg::Bin(result));
    });
}
pub fn empty_bin() {
    // Zero flags keeps Explorer's native destructive-action confirmation.
    unsafe {
        let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Console {
    PowerShell,
    Terminal,
}
impl Console {
    pub fn launch(self, mut start: impl FnMut(&str) -> bool) -> bool {
        let (preferred, fallback) = match self {
            Self::PowerShell => ("pwsh.exe", "powershell.exe"),
            Self::Terminal => ("wt.exe", "cmd.exe"),
        };
        start(preferred) || start(fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_shortcut() {
        let mut g = smooth_core::config::General::default();
        assert!(g.desktop_enabled);
        assert!(g.topmost_enabled);
        assert_eq!(chord(&g.topmost_key), Some((MOD_ALT, VK_T.0.into())));
        assert_ne!(TOPMOST, HOTKEY);
        assert_eq!(chord(&g.desktop_key), Some((MOD_ALT, VK_OEM_3.0.into())));
        g.desktop_enabled = false;
        g.desktop_key = "Ctrl + Shift + F8".into();
        let g: smooth_core::config::General = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert!(!g.desktop_enabled);
        assert_eq!(chord(&g.desktop_key), Some((MOD_CONTROL | MOD_SHIFT, VK_F8.0.into())));
        for s in ["", "A", "Ctrl+F0", "Alt+Shift", "Alt+F25"] {
            assert!(!valid(s));
        }
    }
    #[test]
    fn launch_fallback_only_when_missing() {
        for (tool, names) in [(Console::PowerShell, ["pwsh.exe", "powershell.exe"]), (Console::Terminal, ["wt.exe", "cmd.exe"])] {
            for first in [true, false] {
                let mut seen = vec![];
                assert!(tool.launch(|exe| {
                    seen.push(exe.to_owned());
                    first || seen.len() == 2
                }));
                assert_eq!(seen, names[..if first { 1 } else { 2 }]);
            }
            assert!(!tool.launch(|_| false));
        }
    }
}

pub fn toggle_topmost() -> &'static str {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if h.is_invalid() || pid == std::process::id() || h == GetShellWindow() || h == GetDesktopWindow() {
            return "请选择应用窗口";
        }
        let pinned = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if SetWindowPos(h, Some(if pinned { HWND_NOTOPMOST } else { HWND_TOPMOST }), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE).is_err() {
            return "无法更改该窗口的置顶状态";
        }
        if pinned {
            "已取消置顶"
        } else {
            "当前窗口已置顶"
        }
    }
}

/// A synthetic window owner, never a path accepted by ShellExecute.
pub const FOLDERS: &str = "careydesk:folder-windows";
pub fn file_id(id: &str) -> bool {
    let name = id.rsplit(['\\', '/']).next().unwrap_or(id);
    [FOLDERS, smooth_core::tasks::EXPLORER, "explorer.exe", "CareyFiles.exe", "CareyFiles"].iter().any(|s| name.eq_ignore_ascii_case(s))
}
pub fn file_task(st: &crate::state::State, id: &str) -> bool {
    file_id(id) || st.app(id).is_some_and(|a| file_id(&a.target))
}
pub fn folder_window(exe: &str, class: &str) -> bool {
    matches!(class, "CabinetWClass" | "ExploreWClass") || exe.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("CareyFiles.exe"))
}
pub fn has_folders(st: &crate::state::State) -> bool {
    st.owner.values().any(|id| id == FOLDERS)
}
#[test]
fn folder_pins_classes_and_non_folder_explorer_dialogs() {
    for id in [r"C:\Windows\explorer.exe", "Explorer.EXE", "Microsoft.Windows.Explorer", r"D:\apps\CareyFiles.exe", FOLDERS] {
        assert!(file_id(id));
    }
    assert!(!file_id("other-explorer.exe"));
    assert!(!folder_window("explorer.exe", "#32770"));
    assert!(folder_window("", "CabinetWClass"));
    assert!(folder_window("", "ExploreWClass"));
    assert!(folder_window(r"D:\tools\CareyFiles.exe", "Files"));
}
