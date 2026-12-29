use std::{
    fs, io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{RestartManager::*, Threading::*},
};
use winrust_common::panel::*;

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}
fn check(code: u32) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

fn query(files: &[PathBuf]) -> io::Result<Vec<RM_PROCESS_INFO>> {
    unsafe {
        let mut id = 0;
        let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
        check(RmStartSession(&mut id, 0, key.as_mut_ptr()))?;
        let _session = Session(id);
        let names: Vec<Vec<u16>> = files.iter().map(|p| p.as_os_str().encode_wide().chain([0]).collect()).collect();
        let pointers: Vec<_> = names.iter().map(|p| p.as_ptr()).collect();
        check(RmRegisterResources(id, pointers.len() as u32, pointers.as_ptr(), 0, null(), 0, null()))?;
        let (mut need, mut reason) = (0, 0);
        let mut rows = Vec::new();
        for _ in 0..8 {
            let mut count = rows.len() as u32;
            let ptr = if rows.is_empty() { null_mut() } else { rows.as_mut_ptr() };
            match RmGetList(id, &mut need, &mut count, ptr, &mut reason) {
                ERROR_MORE_DATA => rows.resize(need as usize + 8, RM_PROCESS_INFO::default()),
                code => {
                    check(code)?;
                    rows.truncate(count as usize);
                    return Ok(rows);
                }
            }
        }
        Err(io::Error::other("占用列表持续变化，请重新查询"))
    }
}

fn protected(pid: u32, name: &str, kind: i32) -> bool {
    pid <= 4
        || pid == std::process::id()
        || kind == RmCritical
        || kind == RmService
        || matches!(
            name.to_ascii_lowercase().trim_end_matches(".exe"),
            "" | "system"
                | "registry"
                | "secure system"
                | "memory compression"
                | "csrss"
                | "lsass"
                | "wininit"
                | "smss"
                | "services"
                | "winlogon"
                | "svchost"
                | "dwm"
                | "fontdrvhost"
                | "sihost"
                | "lsaiso"
                | "audiodg"
                | "ntoskrnl"
        )
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Owner {
    pid: u32,
    born: u64,
    name: String,
    path: String,
    kind: i32,
    resources: std::sync::Arc<[PathBuf]>,
}
fn stamp(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
impl Owner {
    // PID alone is not an identity. Validate creation time on the very handle used to terminate.
    fn open(&self, access: u32) -> io::Result<(Handle, String)> {
        unsafe {
            let h = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, self.pid));
            let mut times = [FILETIME::default(); 4];
            if h.0.is_null() || GetProcessTimes(h.0, &mut times[0], &mut times[1], &mut times[2], &mut times[3]) == 0 {
                return Err(io::Error::last_os_error());
            }
            if stamp(times[0]) != self.born {
                return Err(io::Error::other("进程已更换"));
            }
            let mut buf = vec![0; 32768];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut n) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok((h, String::from_utf16_lossy(&buf[..n as usize])))
        }
    }
    fn blocked(&self) -> bool {
        self.path.is_empty() || protected(self.pid, &self.name, self.kind)
    }
    fn terminate(&self) -> io::Result<()> {
        unsafe {
            if self.blocked() {
                return Err(io::Error::other("系统保护或无法核验身份"));
            }
            if !query(&self.resources)?.iter().any(|info| {
                info.Process.dwProcessId == self.pid
                    && stamp(info.Process.ProcessStartTime) == self.born
                    && info.ApplicationType == self.kind
            }) {
                return Err(io::Error::other("占用已解除或进程已更换"));
            }
            let (h, path) = self.open(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)?;
            let mut critical = 1;
            if path != self.path || IsProcessCritical(h.0, &mut critical) == 0 || critical != 0 {
                return Err(io::Error::other("无法安全结束该进程"));
            }
            if TerminateProcess(h.0, 1) == 0 {
                return Err(io::Error::last_os_error());
            }
            if WaitForSingleObject(h.0, 3000) != WAIT_OBJECT_0 {
                return Err(io::Error::other("等待退出超时"));
            }
            Ok(())
        }
    }
    fn row(&self) -> String {
        let kind = match self.kind {
            1 => "应用",
            2 => "窗口",
            3 => "服务",
            4 => "资源管理器",
            5 => "控制台",
            1000 => "关键系统进程",
            _ => "其他",
        };
        format!(
            "  PID {}    {}    {}    {}{}",
            self.pid,
            self.name,
            kind,
            if self.blocked() { "[受保护] " } else { "" },
            if self.path.is_empty() { "路径不可读" } else { &self.path }
        )
    }
}

fn owners(path: &Path) -> io::Result<(Vec<Owner>, usize)> {
    // Restart Manager accepts file resources only. Never register a directory as a file.
    let mut stack = vec![std::path::absolute(path)?];
    let mut files = vec![];
    let mut found = vec![];
    let mut skipped = 0;
    let mut seen = std::collections::HashSet::new();
    while let Some(p) = stack.pop() {
        let meta = fs::symlink_metadata(&p)?;
        if meta.file_attributes() & 0x400 != 0 {
            skipped += 1
        } else if meta.is_dir() {
            match fs::read_dir(&p) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(e) => stack.push(e.path()),
                            Err(_) => skipped += 1,
                        }
                    }
                }
                Err(_) => skipped += 1,
            }
        } else {
            files.push(p)
        }
        if !files.is_empty() && (stack.is_empty() || files.len() >= 512) {
            let resources: std::sync::Arc<[PathBuf]> = std::mem::take(&mut files).into();
            for info in query(&resources)? {
                let pid = info.Process.dwProcessId;
                let born = stamp(info.Process.ProcessStartTime);
                if !seen.insert((pid, born)) {
                    continue;
                }
                let mut owner = Owner {
                    pid,
                    born,
                    kind: info.ApplicationType,
                    resources: resources.clone(),
                    name: String::from_utf16_lossy(&info.strAppName).trim_end_matches('\0').into(),
                    path: String::new(),
                };
                if let Ok((_, path)) = owner.open(0) {
                    owner.name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned();
                    owner.path = path;
                }
                found.push(owner);
            }
        }
    }
    Ok((found, skipped))
}

pub fn show() {
    std::thread::spawn(|| {
        let (tx, rx) = mpsc::channel();
        let mut list: Vec<Owner> = vec![];
        let mut last = String::new();
        let mut busy = false;
        run(
            "CareyTaskMgr  /  文件占用",
            &["选择文件", "选择文件夹", "查询 / 刷新", "结束进程解锁"],
            |ui, id| {
                let mut ending = None;
                match id {
                    0 => {
                        ui.enable(4, false);
                        ui.status("粘贴路径或拖入文件、文件夹。文件夹会递归检查其中的文件。");
                        return;
                    }
                    INPUT | LIST => {
                        ui.enable(
                            4,
                            !busy && ui.input() == last && ui.selected().and_then(|i| list.get(i)).is_some_and(|o| !o.blocked()),
                        );
                        return;
                    }
                    TICK => {
                        if let Ok((msg, result)) = rx.try_recv() {
                            busy = false;
                            ui.enable(3, true);
                            if ui.input() != last {
                                ui.status("路径已更改，请重新查询");
                                return;
                            }
                            match result {
                                Ok((rows, skipped)) => {
                                    list = rows;
                                    ui.rows(list.iter().map(Owner::row));
                                    ui.status(&format!(
                                        "{msg}检测到 {} 个文件占用进程，跳过 {skipped} 项。选择进程可解锁。",
                                        list.len()
                                    ));
                                }
                                Err(e) => ui.status(&format!("{msg}查询失败  {e}")),
                            }
                        }
                        return;
                    }
                    _ if busy => return,
                    1 | 2 => {
                        if let Some(p) = ui.pick(id == 2) {
                            ui.text(INPUT, &p.to_string_lossy())
                        } else {
                            return;
                        }
                    }
                    4 => {
                        let Some(index) = ui.selected() else { return };
                        let Some(owner) = list.get(index) else { return };
                        if last != ui.input() || owner.blocked() {
                            return;
                        }
                        if !ui.confirm(&format!(
                            "结束 {}（PID {}）以解锁？\n{}\n\n未保存的内容将丢失。",
                            owner.name, owner.pid, owner.path
                        )) {
                            return;
                        }
                        ending = Some(list.swap_remove(index));
                    }
                    3 | DROP => {}
                    _ => return,
                }
                last = ui.input();
                if last.is_empty() {
                    ui.status("请先选择文件或输入路径");
                    return;
                }
                list.clear();
                ui.rows([]);
                ui.enable(4, false);
                ui.enable(3, false);
                busy = true;
                ui.status("正在查询文件占用…");
                let (tx, path) = (tx.clone(), last.clone());
                std::thread::spawn(move || {
                    let prefix = match ending.map(|owner| owner.terminate()) {
                        None => String::new(),
                        Some(Ok(())) => "已结束，复查结果  ".into(),
                        Some(Err(e)) => format!("未结束进程 {e}。复查结果  "),
                    };
                    let _ = tx.send((prefix, owners(Path::new(&path))));
                });
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protects_critical_services_self_and_system_images() {
        for name in ["System", "CSRSS.EXE", "lsass.exe", "smss.exe", "wininit.exe", "services.exe", "winlogon.exe"] {
            assert!(protected(12345, name, RmMainWindow))
        }
        assert!(protected(871, "app.exe", RmCritical));
        assert!(protected(std::process::id(), "test.exe", RmConsole));
        assert!(!protected(12345, "editor.exe", RmMainWindow));
    }
    #[test]
    fn restart_manager_finds_open_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let p = std::env::temp_dir().join(format!("carey-rm-{}.txt", std::process::id()));
        let lock = fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&p).unwrap();
        let result = owners(&p);
        drop(lock);
        fs::remove_file(p).unwrap();
        assert!(result.unwrap().0.iter().any(|o| o.pid == std::process::id() && o.blocked()));
    }
}
