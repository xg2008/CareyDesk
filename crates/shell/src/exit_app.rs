//! Explicit "完全退出": identify a single application by full image path, and
//! pin its process identities before requesting a graceful close.
use crate::{careydesk, desktop, jobs::{Link, Msg}, state::State};
use smooth_platform::{util::{self, hwnd}, wins};
use std::{collections::HashSet, path::Path, time::Duration};
use windows::core::BOOL;
use windows::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::WindowsAndMessaging::*,
};

fn basename(path: &str) -> String {
    Path::new(path).file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn protected(path: &str) -> bool {
    matches!(basename(path).as_str(), "" | "explorer.exe" | "careydesk.exe" | "smooth-shell.exe" |
        "applicationframehost.exe" | "sihost.exe" | "shellexperiencehost.exe" | "startmenuexperiencehost.exe" |
        "dwm.exe" | "winlogon.exe" | "csrss.exe" | "svchost.exe" | "runtimebroker.exe" | "taskhostw.exe" |
        "careyclashservice.exe" | "mihomo.exe")
}

fn close_folders() {
    for h in desktop::top_windows() {
        let mut buf = [0u16; 80];
        let n = unsafe { GetClassNameW(hwnd(h), &mut buf) };
        if String::from_utf16_lossy(&buf[..n as usize]) == "CabinetWClass"
            && util::process_path(wins::pid(hwnd(h))).is_some_and(|p| basename(&p) == "explorer.exe") {
            wins::close(h);
        }
    }
}

pub fn app(st: &State, id: &str, link: Link) {
    if id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
        return close_folders();
    }
    let mut paths = HashSet::new();
    for w in &st.wins {
        if st.owner.get(&w.hwnd).is_some_and(|o| o == id)
            && util::process_path(w.pid).is_some_and(|p| p.eq_ignore_ascii_case(&w.exe)) {
            paths.insert(w.exe.to_lowercase());
        }
    }
    if id == careydesk::ICON_CLASH {
        let pid = careydesk::clash_main().map(|h| wins::pid(hwnd(h)))
            .or_else(|| careydesk::find_careyclash_tray(st).map(|i| smooth_platform::tray::owner_pid(&i)));
        if let Some(p) = pid.and_then(util::process_path).filter(|p| careydesk::clash_exe(p)) {
            paths.insert(p.to_lowercase());
        } else if let Some(dir) = std::env::var_os("ProgramFiles") {
            paths.insert(Path::new(&dir).join("CareyClash").join("CareyClash.exe").to_string_lossy().to_lowercase());
        }
    }
    if paths.is_empty() {
        let target = st.app(id).map_or(id, |a| if a.target.is_empty() { id } else { &a.target });
        if Path::new(target).is_absolute() && target.to_lowercase().ends_with(".exe") {
            paths.insert(target.to_lowercase());
        }
    }
    exit(paths, link);
}

pub fn tray(pid: u32, link: Link) {
    if pid == std::process::id() { return; }
    if let Some(path) = util::process_path(pid) {
        exit(HashSet::from([path.to_lowercase()]), link);
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } }
}

struct Process {
    pid: u32,
    born: u64,
    handle: Handle,
}

fn session(pid: u32) -> Option<u32> {
    let mut s = 0;
    unsafe { ProcessIdToSessionId(pid, &mut s).ok()?; }
    Some(s)
}

fn pin(pid: u32, path: &str, current_session: u32) -> Option<Process> {
    if pid <= 4 || pid == std::process::id() || wins::is_shell(pid) || protected(path) || session(pid) != Some(current_session) { return None; }
    unsafe {
        let handle = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).ok()?);
        let mut critical = BOOL::default();
        IsProcessCritical(handle.0, &mut critical).ok()?;
        if critical.as_bool() || !util::process_path(pid)?.eq_ignore_ascii_case(path) { return None; }
        let (mut born, mut end, mut kernel, mut user) = Default::default();
        GetProcessTimes(handle.0, &mut born, &mut end, &mut kernel, &mut user).ok()?;
        Some(Process { pid, born: (u64::from(born.dwHighDateTime) << 32) | u64::from(born.dwLowDateTime), handle })
    }
}

fn snapshot() -> Option<Vec<(u32, u32, String)>> {
    unsafe {
        let snap = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut rows = vec![];
        Process32FirstW(snap.0, &mut e).ok()?;
        loop {
            rows.push((e.th32ProcessID, e.th32ParentProcessID, util::text(&e.szExeFile).to_lowercase()));
            if Process32NextW(snap.0, &mut e).is_err() { break; }
        }
        Some(rows)
    }
}

fn terminate(paths: HashSet<String>) -> Option<()> {
    let current = session(std::process::id())?;
    let names: HashSet<_> = paths.iter().map(|p| basename(p)).collect();
    let rows = snapshot()?;
    let mut tree = vec![];
    let mut failed = false;
    let mut visited = HashSet::new();
    for (pid, _, name) in &rows {
        if !names.contains(name) || session(*pid) != Some(current) { continue; }
        let Some(path) = util::process_path(*pid) else { continue };
        if paths.contains(&path.to_lowercase()) {
            visited.insert(*pid);
            if let Some(p) = pin(*pid, &path, current) { tree.push(p); } else { failed = true; }
        }
    }
    // A stale parent PID is not evidence of descent if the child is older than its alleged parent.
    let mut index = 0;
    // The proxy core has its own lifecycle. Only close matching desktop executables,
    // even when a launcher made a service or network helper a child of CareyClash.
    while !names.contains("careyclash.exe") && index < tree.len() {
        let (parent, born) = (tree[index].pid, tree[index].born);
        for &(pid, ppid, _) in &rows {
            if ppid != parent || !visited.insert(pid) { continue; }
            if let Some(path) = util::process_path(pid).filter(|p| !protected(p)) {
                if let Some(child) = pin(pid, &path, current) {
                    if child.born >= born { tree.push(child); }
                } else if session(pid) == Some(current) { failed = true; }
            }
        }
        index += 1;
    }
    if tree.is_empty() { return None; }
    for h in desktop::top_windows() {
        let pid = wins::pid(hwnd(h));
        if tree.iter().any(|p| p.pid == pid) && (wins::on_taskbar(hwnd(h)) || wins::title(h).starts_with("CareyClash")) {
            unsafe { let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
        }
    }
    std::thread::sleep(Duration::from_millis(400));
    for p in tree.iter().rev() {
        unsafe {
            if WaitForSingleObject(p.handle.0, 0) == WAIT_TIMEOUT {
                let _ = TerminateProcess(p.handle.0, 1);
                failed |= WaitForSingleObject(p.handle.0, 500) != WAIT_OBJECT_0;
            }
        }
    }
    (!failed).then_some(())
}

fn exit(paths: HashSet<String>, link: Link) {
    if paths.iter().any(|p| basename(p) == "explorer.exe") { return close_folders(); }
    util::thread("exit-app", move || {
        if paths.is_empty() || paths.iter().any(|p| protected(p)) || terminate(paths).is_none() {
            link.send(Msg::ExitFailed);
        }
    });
}

#[test]
fn explorer_and_self_are_never_tree_targets() {
    for s in [r"C:\Windows\EXPLORER.exe", "CareyDesk.exe", "CareyClashService.exe", "mihomo.exe", "ApplicationFrameHost.exe"] {
        assert!(protected(s));
    }
    assert!(!protected("CareyClash.exe"));
}
