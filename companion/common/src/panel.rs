//! Native auxiliary windows. Each owns its message loop on a separate STA.
//! Commands are queued so modal dialogs never re-enter a mutable controller.
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::EnableWindow, Shell::*, WindowsAndMessaging::*},
    },
    w,
};
pub const INPUT: usize = 10;
pub const LIST: usize = 11;
pub const STATUS: usize = 12;
pub const DROP: usize = 13;
pub const TICK: usize = 14;
const ACTION: u32 = WM_APP + 17;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub struct Panel {
    hwnd: HWND,
    font: HFONT,
}
impl Panel {
    fn child(&self, id: usize) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id as i32) }
    }
    pub fn text(&self, id: usize, s: &str) {
        unsafe {
            SetWindowTextW(self.child(id), wide(s).as_ptr());
        }
    }
    pub fn status(&self, s: &str) {
        self.text(STATUS, s)
    }
    pub fn input(&self) -> String {
        unsafe {
            let mut buf = vec![0; 32768];
            let n = GetWindowTextW(self.child(INPUT), buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n as usize]).trim().trim_matches('"').to_string()
        }
    }
    pub fn enable(&self, id: usize, yes: bool) {
        unsafe {
            EnableWindow(self.child(id), yes as i32);
        }
    }
    pub fn confirm(&self, msg: &str) -> bool {
        unsafe {
            MessageBoxW(self.hwnd, wide(msg).as_ptr(), w!("CareyDesk · 确认操作"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING)
                == IDYES
        }
    }
    pub fn selected(&self) -> Option<usize> {
        unsafe { SendMessageW(self.child(LIST), LB_GETCURSEL, 0, 0).try_into().ok() }
    }
    pub fn rows(&self, rows: impl IntoIterator<Item = String>) {
        unsafe {
            let list = self.child(LIST);
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            let mut width = 0;
            for row in rows {
                let s = wide(&row);
                width = width.max(s.len() * 18);
                if SendMessageW(list, LB_ADDSTRING, 0, s.as_ptr() as isize) < 0 {
                    break;
                }
            }
            SendMessageW(list, LB_SETHORIZONTALEXTENT, width, 0);
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null(), 1);
        }
    }
    pub fn pick(&self, folder: bool) -> Option<PathBuf> {
        unsafe {
            let mut buf = vec![0; 32768];
            if folder {
                let info = BROWSEINFOW {
                    hwndOwner: self.hwnd,
                    lpszTitle: w!("选择扫描文件夹"),
                    ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                    ..Default::default()
                };
                let pidl = SHBrowseForFolderW(&info);
                if pidl.is_null() {
                    return None;
                }
                let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
                CoTaskMemFree(pidl.cast());
                if ok == 0 {
                    return None;
                }
            } else {
                let mut info = OPENFILENAMEW {
                    lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
                    hwndOwner: self.hwnd,
                    lpstrFile: buf.as_mut_ptr(),
                    nMaxFile: buf.len() as u32,
                    Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
                    ..Default::default()
                };
                if GetOpenFileNameW(&mut info) == 0 {
                    return None;
                }
            }
            Some(String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0)?]).into())
        }
    }
    fn add(&self, id: usize, class: &str, label: &str, flags: u32) {
        unsafe {
            let h = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | flags,
                0,
                0,
                0,
                0,
                self.hwnd,
                id as _,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(h, WM_SETFONT, self.font as usize, 1);
        }
    }
}

fn layout(h: HWND) {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let (width, height) = (r.right - 36, r.bottom);
        let place = |id, x, y, w, b| {
            MoveWindow(GetDlgItem(h, id), x, y, w, b, 1);
        };
        let count = (1..=6).take_while(|&i| !GetDlgItem(h, i).is_null()).count() as i32;
        for i in 0..count {
            let w = (width + 6) / count;
            place(i + 1, 18 + i * w, 16, w - 6, 36);
        }
        place(INPUT as i32, 18, 65, width, 32);
        place(STATUS as i32, 18, 110, width, 28);
        place(LIST as i32, 18, 144, width, height - 162);
    }
}
struct Colors {
    bg: u32,
    text: u32,
    accent: u32,
    brush: HBRUSH,
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let colors = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Colors;
        match m {
            WM_SIZE => layout(h),
            WM_GETMINMAXINFO => {
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 780, y: 400 };
            }
            WM_COMMAND => {
                let id = w & 65535;
                if (id <= 6 && w >> 16 == 0)
                    || (id == INPUT && w >> 16 == EN_CHANGE as usize)
                    || (id == LIST && w >> 16 == LBN_SELCHANGE as usize)
                {
                    PostMessageW(h, ACTION, id, 0);
                }
            }
            WM_DROPFILES => {
                let drop = w as HDROP;
                let mut buf = vec![0; 32768];
                if DragQueryFileW(drop, 0, buf.as_mut_ptr(), buf.len() as u32) > 0 {
                    SetWindowTextW(GetDlgItem(h, INPUT as i32), buf.as_ptr());
                    PostMessageW(h, ACTION, DROP, 0);
                }
                DragFinish(drop);
            }
            WM_ERASEBKGND if !colors.is_null() => {
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                FillRect(w as _, &r, (*colors).brush);
                return 1;
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX if !colors.is_null() => {
                let c = &*colors;
                SetBkColor(w as _, c.bg);
                SetTextColor(w as _, if l as HWND == GetDlgItem(h, STATUS as i32) { c.accent } else { c.text });
                return c.brush as isize;
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        0
    }
}

pub fn run(title: &str, buttons: &[&str], mut command: impl FnMut(&Panel, usize)) {
    unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let pal = crate::style::pal();
        let mut colors = Colors {
            bg: pal.bg,
            text: pal.text,
            accent: pal.accent,
            brush: CreateSolidBrush(pal.bg),
        };
        let inst = GetModuleHandleW(null());
        let class = w!("CareyDeskAuxPanel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let p = crate::place::centered(1060, 610);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class,
            wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            p.x,
            p.y,
            p.w,
            p.h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if !hwnd.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::addr_of_mut!(colors) as isize);
            crate::icons::apply(hwnd, 1);
            let panel = Panel { hwnd, font: CreateFontW(-17, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI")) };
            for (i, label) in buttons.iter().enumerate() {
                panel.add(i + 1, "BUTTON", label, WS_TABSTOP);
            }
            panel.add(INPUT, "EDIT", "", WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32);
            panel.add(STATUS, "STATIC", "", 0x80 /* SS_NOPREFIX */);
            panel.add(
                LIST,
                "LISTBOX",
                "",
                WS_BORDER | WS_TABSTOP | WS_VSCROLL | WS_HSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
            );
            layout(hwnd);
            command(&panel, 0);
            ShowWindow(hwnd, SW_SHOW);
            SetTimer(hwnd, 1, 125, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                match msg.message {
                    m if msg.hwnd == hwnd && m == crate::style::msg() => {
                        crate::style::reload();
                        let pal = crate::style::pal();
                        let brush = CreateSolidBrush(pal.bg);
                        if !brush.is_null() {
                            DeleteObject(colors.brush);
                            colors = Colors { bg: pal.bg, text: pal.text, accent: pal.accent, brush };
                            RedrawWindow(hwnd, null(), null_mut(), RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN);
                        }
                    }
                    ACTION if msg.hwnd == hwnd => command(&panel, msg.wParam),
                    WM_TIMER if msg.hwnd == hwnd => command(&panel, TICK),
                    _ => {
                        if IsDialogMessageW(hwnd, &msg) == 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
            DeleteObject(panel.font);
        }
        DeleteObject(colors.brush);
        if com >= 0 {
            CoUninitialize()
        }
    }
}
