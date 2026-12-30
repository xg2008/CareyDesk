use super::*;
use windows::{
    core::PCWSTR,
    Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, Input::KeyboardAndMouse::EnableWindow},
    },
};

pub const INSTALL: isize = 1;
pub const REMOVE_APP: isize = 30;

pub fn choose(setup: &mut Setup) -> Result<isize> {
    // DialogBoxParamW is modal. The borrowed setup outlives every callback.
    let result = unsafe { DialogBoxParamW(Some(GetModuleHandleW(None)?.into()), PCWSTR(101 as *const u16), None, Some(proc), LPARAM(setup as *mut _ as isize)) };
    if result < 0 {
        return Err(windows::core::Error::from_thread().into());
    }
    Ok(result)
}

unsafe fn browse(h: HWND) -> windows::core::Result<PathBuf> {
    let picker: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    picker.SetOptions(picker.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
    picker.Show(Some(h))?;
    let path = PathBuf::from(util::take(picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?));
    Ok(if is_app_dir(&path) { path } else { path.join(APP) })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if let Some(result) = carey_native::skin(h.0,msg,w.0,l.0) {return result;}
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l.0);
        let s = &*(l.0 as *const Setup);
        let _ = SetWindowTextW(h, &HSTRING::from(format!("CareyDesk v{DISPLAY_VERSION}")));
        // Use Unicode Win32 calls so resource compiler code pages cannot corrupt labels.
        for (id, title) in [
            (10, w!("当前用户安装")),
            (12, w!("浏览…")),
            (20, w!("安装实用工具箱（文件、看图、任务管理、磁盘分析与维护）")),
            (21, w!("创建桌面快捷方式")),
            (22, w!("开机自动启动")),
            (23, w!("完成后启动 CareyDesk")),
            (31, w!("卸载选项")),
            (24, w!("同时清除个人配置、待办和剪贴板数据")),
            (30, w!("一键卸载并还原")),
            (1, w!("安装")),
            (2, w!("取消")),
        ] {
            let _ = SetDlgItemTextW(h, id, title);
        }
        let _ = SetDlgItemTextW(h, 11, &HSTRING::from(s.target.as_os_str()));
        for (id, on) in [(20, s.tools), (21, s.desktop), (22, s.autostart), (23, s.launch)] {
            let _ = CheckDlgButton(h, id, if on { BST_CHECKED } else { BST_UNCHECKED });
        }
        if s.existing {
            let _ = SetDlgItemTextW(h, 10, w!("已检测到 CareyDesk，升级将保留个人配置"));
            let _ = SetDlgItemTextW(h, 1, w!("升级 / 修复"));
            if let Ok(c) = GetDlgItem(Some(h), 12) {
                let _ = EnableWindow(c, false);
            }
            if s.tools && s.target.join("tools").is_dir() {
                if let Ok(c) = GetDlgItem(Some(h), 20) {
                    let _ = EnableWindow(c, false);
                }
            }
        } else {
            for id in [24, 30, 31] {
                if let Ok(c) = GetDlgItem(Some(h), id) {
                    let _ = ShowWindow(c, SW_HIDE);
                }
            }
        }
        return 1;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Setup;
    if ptr.is_null() {
        return 0;
    }
    let checked = |id| IsDlgButtonChecked(h, id) == BST_CHECKED.0;
    let action = (w.0 & 0xffff) as isize;
    match action {
        2 => {
            let _ = EndDialog(h, 0);
        }
        12 if !(*ptr).existing => {
            if let Ok(path) = browse(h) {
                (*ptr).target = path;
                // Use Unicode Win32 calls so resource compiler code pages cannot corrupt labels.
                for (id, title) in [
                    (10, w!("当前用户安装")),
                    (12, w!("浏览…")),
                    (20, w!("安装实用工具箱（文件、看图、任务管理、磁盘分析与维护）")),
                    (21, w!("创建桌面快捷方式")),
                    (22, w!("开机自动启动")),
                    (23, w!("完成后启动 CareyDesk")),
                    (31, w!("卸载选项")),
                    (24, w!("同时清除个人配置、待办和剪贴板数据")),
                    (30, w!("一键卸载并还原")),
                    (1, w!("安装")),
                    (2, w!("取消")),
                ] {
                    let _ = SetDlgItemTextW(h, id, title);
                }
                let _ = SetDlgItemTextW(h, 11, &HSTRING::from((*ptr).target.as_os_str()));
            }
        }
        INSTALL | REMOVE_APP => {
            if action == REMOVE_APP {
                if !(*ptr).existing {
                    return 0;
                }
                let prompt = if checked(24) {
                    w!("确认卸载并还原，同时清除个人配置、待办和剪贴板数据？")
                } else {
                    w!("确认卸载并还原任务栏、看图器关联和快捷方式？个人数据将保留。")
                };
                if carey_native::message(h.0,prompt.0,w!("CareyDesk").0, MB_YESNO.0) != IDYES.0 {
                    return 1;
                }
            }
            (*ptr).tools = checked(20);
            (*ptr).desktop = checked(21);
            (*ptr).autostart = checked(22);
            (*ptr).launch = checked(23);
            (*ptr).clean = checked(24);
            let _ = EndDialog(h, action);
        }
        _ => return 0,
    }
    1
}

#[test]
fn hidden_dialog_keeps_the_upgrade_and_restore_controls() -> Result<()> {
    let mut setup = Setup { existing: true, target: PathBuf::from("CareyDesk"), desktop_link: PathBuf::new(), tools: true, desktop: false, autostart: false, launch: true, clean: false };
    unsafe {
        let hwnd = CreateDialogParamW(Some(GetModuleHandleW(None)?.into()), PCWSTR(101 as *const u16), None, Some(proc), LPARAM(&mut setup as *mut _ as isize))?;
        assert!(!IsWindowVisible(hwnd).as_bool());
        for (id, title) in [(1, "升级 / 修复"), (30, "一键卸载并还原")] {
            let mut buf = [0; 64];
            GetWindowTextW(GetDlgItem(Some(hwnd), id)?, &mut buf);
            assert_eq!(util::text(&buf), title);
        }
        assert_eq!(IsDlgButtonChecked(hwnd, 20), BST_CHECKED.0);
        assert_eq!(IsDlgButtonChecked(hwnd, 24), BST_UNCHECKED.0);
        DestroyWindow(hwnd)?;
    }
    Ok(())
}
