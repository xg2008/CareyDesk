//! Native auxiliary windows. Each owns its message loop on a separate STA.
//! Commands are queued so modal dialogs never re-enter a mutable controller.
use crate::style::{self, Pal, mix};
use std::{
    cell::Cell,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::{DRAWITEMSTRUCT, Dialogs::*, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, SetWindowTheme, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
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
    pub fn page(&self, page: usize) {
        unsafe {
            let c = &*(GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const Colors);
            c.page.set(page);
            RedrawWindow(self.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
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
        unsafe { carey_native::message(self.hwnd, wide(msg).as_ptr(), w!("CareyDesk · 确认操作"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING) == IDYES }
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
            let dc = GetDC(list);
            let old = SelectObject(dc, SendMessageW(list, WM_GETFONT, 0, 0) as _);
            let mut size = SIZE::default();
            for row in rows {
                let s = wide(&row);
                GetTextExtentPoint32W(dc, s.as_ptr(), (s.len() - 1) as i32, &mut size);
                width = width.max(size.cx + scale(self.hwnd, 20));
                if SendMessageW(list, LB_ADDSTRING, 0, s.as_ptr() as isize) < 0 {
                    break;
                }
            }
            SelectObject(dc, old);
            ReleaseDC(list, dc);
            SendMessageW(list, LB_SETHORIZONTALEXTENT, width as usize, 0);
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            ShowWindow(list, if width > 0 { SW_SHOWNA } else { SW_HIDE });
            InvalidateRect(self.hwnd, null(), 0);
            InvalidateRect(list, null(), 1);
        }
    }
    pub fn pick(&self, folder: bool) -> Option<PathBuf> {
        unsafe {
            let mut buf = vec![0; 32768];
            if folder {
                let info = BROWSEINFOW { hwndOwner: self.hwnd, lpszTitle: w!("选择扫描文件夹"), ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE, ..Default::default() };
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
            let h = CreateWindowExW(0, wide(class).as_ptr(), wide(label).as_ptr(), WS_CHILD | WS_VISIBLE | flags, 0, 0, 0, 0, self.hwnd, id as _, GetModuleHandleW(null()), null());
            SetWindowTheme(h, if style::style().light(){w!("Explorer")}else{w!("DarkMode_Explorer")}, null());
        }
    }
}

fn px(dpi: u32, n: i32) -> i32 {
    (dpi as i32 * n + 48) / 96
}

fn scale(h: HWND, n: i32) -> i32 {
    px(unsafe { GetDpiForWindow(h) }, n)
}

fn button_x(i: i32, width: i32, dpi: u32) -> i32 {
    if i < 3 { px(dpi, 22 + i * 108) } else { width - px(dpi, 20 + (6 - i) * 120 - 8) }
}

fn layout(h: HWND) {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let dpi = GetDpiForWindow(h);
        let d = |n| px(dpi, n);
        let place = |id, x, y, w, b| {
            MoveWindow(GetDlgItem(h, id), x, d(y), w, b, 1);
        };
        for i in 0..6 {
            place(i + 1, button_x(i, r.right, dpi), 20, d(if i < 3 { 104 } else { 112 }), d(36));
        }
        place(INPUT as i32, d(35), 82, r.right - d(70), d(23));
        place(STATUS as i32, d(24), 122, r.right - d(48), d(24));
        place(LIST as i32, d(26), 196, r.right - d(52), (r.bottom - d(222)).max(1));
        InvalidateRect(h, null(), 0);
    }
}

struct Colors {
    p: Pal,
    field: HBRUSH,
    bg: HBRUSH,
    font: Cell<HFONT>,
    page: Cell<usize>,
    hot: Cell<HWND>,
}

impl Colors {
    fn new() -> Self {
        let p = *style::pal();
        unsafe { Self { p, field: CreateSolidBrush(p.hover), bg: CreateSolidBrush(p.bg), font: Cell::new(null_mut()), page: Cell::new(1), hot: Cell::new(null_mut()) } }
    }
    fn apply(&self, h: HWND) {
        style::set_dark_title_bar(h, !style::style().light());
        unsafe {
            for (attr, color) in [(DWMWA_CAPTION_COLOR, self.p.bg), (DWMWA_TEXT_COLOR, self.p.text), (DWMWA_BORDER_COLOR, self.p.line)] {
                DwmSetWindowAttribute(h, attr as u32, (&raw const color).cast(), 4);
            }
        }
    }
    fn font(&self, h: HWND, dpi: u32) {
        unsafe {
            let font = CreateFontW(-px(dpi, 15), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI"));
            if font.is_null() {
                return;
            }
            for id in (1..=6).chain([INPUT, STATUS, LIST]) {
                SendMessageW(GetDlgItem(h, id as i32), WM_SETFONT, font as usize, 1);
            }
            let old = self.font.replace(font);
            if !old.is_null() {
                DeleteObject(old);
            }
        }
    }
}

impl Drop for Colors {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.field);
            DeleteObject(self.bg);
            if !self.font.get().is_null() {
                DeleteObject(self.font.get());
            }
        }
    }
}

// Track hover in the existing message loop so other common-library clients
// need no comctl32 v6 subclass imports.
fn hover(c: &Colors, msg: &MSG, parent: HWND) {
    unsafe {
        let h = msg.hwnd;
        if msg.message == WM_MOUSEMOVE && GetParent(h) == parent && (1..=6).contains(&GetDlgCtrlID(h)) && c.hot.get() != h {
            let old = c.hot.replace(h);
            if !old.is_null() {
                InvalidateRect(old, null(), 0);
            }
            TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
            InvalidateRect(h, null(), 0);
        } else if msg.message == WM_MOUSELEAVE && c.hot.get() == h {
            c.hot.set(null_mut());
            InvalidateRect(h, null(), 0);
        }
    }
}

fn rounded(dc: HDC, r: RECT, diameter: i32, fill: u32, border: u32) {
    unsafe {
        let pen = SelectObject(dc, GetStockObject(DC_PEN));
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCPenColor(dc, border);
        SetDCBrushColor(dc, fill);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, diameter, diameter);
        SelectObject(dc, pen);
        SelectObject(dc, brush);
    }
}

fn label(dc: HDC, mut r: RECT, s: &str, ink: u32, align: u32) {
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, ink);
        DrawTextW(dc, wide(s).as_mut_ptr(), -1, &mut r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align);
    }
}

// Preserve hue while keeping white labels readable even on very bright custom accents.
fn primary(accent: u32) -> u32 {
    let [r, g, b, _] = accent.to_le_bytes().map(u32::from);
    let light = (r * 3 + g * 6 + b) / 10;
    mix(accent, 0, 1.0 - 104.0 / light.max(104) as f32)
}

fn button(c: &Colors, item: &DRAWITEMSTRUCT) {
    unsafe {
        let p = c.p;
        let id = item.CtlID as usize;
        let h = item.hwndItem;
        let dc = item.hDC;

        let active = id == c.page.get() || id == 5;
        let disabled = item.itemState & ODS_DISABLED != 0;
        let group = id <= 3;
        let mut fill = if active {
            if style::bridge().is_some() {p.accent} else {primary(p.accent)}
        } else if group {
            p.hover
        } else {
            p.active
        };
        if disabled {
            fill = p.hover;
        } else if item.itemState & ODS_SELECTED != 0 {
            fill = mix(fill, 0, 0.22);
        } else if c.hot.get() == h {
            fill = mix(fill, p.text, 0.09);
        }
        let focus = item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS;
        let border = if focus {
            p.text
        } else if active && !disabled {
            mix(fill, p.accent, 0.5)
        } else {
            fill
        };
        FillRect(dc, &item.rcItem, if group { c.field } else { c.bg });
        rounded(dc, item.rcItem, scale(h, 16), fill, border);
        let mut text = [0; 96];
        let n = GetWindowTextW(h, text.as_mut_ptr(), text.len() as i32);
        let old = SelectObject(dc, c.font.get());
        let ink = if disabled {
            p.dim
        } else if active {
            if style::bridge().is_some_and(|t|t.dark) {p.bg} else {0xffffff}
        } else {
            p.text
        };
        label(dc, item.rcItem, &String::from_utf16_lossy(&text[..n as usize]), ink, DT_CENTER);
        SelectObject(dc, old);
    }
}

fn paint(h: HWND, c: &Colors) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let mut bounds = RECT::default();
        GetClientRect(h, &mut bounds);
        let p = c.p;
        let d = |n| scale(h, n);
        let right = bounds.right - d(20);
        let band = |top, bottom| RECT { left: d(20), top: d(top), right, bottom: d(bottom) };
        FillRect(dc, &bounds, c.bg);
        rounded(dc, RECT { left: d(18), right: d(346), ..band(16, 60) }, d(22), p.hover, p.hover);
        rounded(dc, band(72, 113), d(18), p.hover, p.line);
        let bottom = bounds.bottom - d(20);
        rounded(dc, RECT { bottom, ..band(154, 194) }, d(22), p.hover, p.line);
        let old = SelectObject(dc, c.font.get());
        let (title, empty) = match c.page.get() {
            2 => ("软件列表     /     名称、版本、发布商、大小与安装日期", "没有匹配的软件"),
            3 => ("启动项目     /     来源、状态与启动命令", "没有匹配的启动项"),
            _ => ("扫描结果     /     分组、保留状态、大小与文件路径", "扫描后，重复文件将在这里分组显示"),
        };
        label(dc, RECT { left: d(36), ..band(154, 193) }, title, p.text, DT_LEFT);
        SetDCBrushColor(dc, p.line);
        FillRect(dc, &RECT { left: d(22), right: right - d(2), top: d(193), bottom: d(193) + 1 }, GetStockObject(DC_BRUSH) as _);
        if SendMessageW(GetDlgItem(h, LIST as i32), LB_GETCOUNT, 0, 0) == 0 {
            label(dc, RECT { bottom, ..band(194, 195) }, empty, p.dim, DT_CENTER);
        }
        SelectObject(dc, old);
        EndPaint(h, &ps);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let colors = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Colors;
        match m {
            WM_SIZE if w != SIZE_MINIMIZED as usize => layout(h),
            WM_DPICHANGED if !colors.is_null() => {
                let r = &*(l as *const RECT);
                (*colors).font(h, w as u32 & 65535);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
                layout(h);
            }
            WM_PAINT if !colors.is_null() => paint(h, &*colors),
            WM_DRAWITEM if !colors.is_null() && (1..=6).contains(&w) => {
                button(&*colors, &*(l as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_GETMINMAXINFO => {
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: scale(h, 760), y: scale(h, 380) };
            }
            WM_COMMAND => {
                let id = w & 65535;
                if (id <= 6 && w >> 16 == 0) || (id == INPUT && w >> 16 == EN_CHANGE as usize) || (id == LIST && w >> 16 == LBN_SELCHANGE as usize) {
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
            WM_ERASEBKGND => return 1,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX if !colors.is_null() => {
                let c = &*colors;
                let status = l as HWND == GetDlgItem(h, STATUS as i32);
                SetBkColor(w as _, if status { c.p.bg } else { c.p.hover });
                SetTextColor(w as _, if status { mix(c.p.dim, c.p.text, 0.35) } else { c.p.text });
                return if status { c.bg } else { c.field } as isize;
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
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut colors = Colors::new();
        let inst = GetModuleHandleW(null());
        let class = w!("CareyDeskAuxPanel");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..Default::default() });
        let dpi = GetDpiForSystem();
        let p = crate::place::centered(px(dpi, 1060), px(dpi, 610));
        let hwnd = CreateWindowExW(WS_EX_ACCEPTFILES, class, wide(title).as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, p.x, p.y, p.w, p.h, null_mut(), null_mut(), inst, null());
        if !hwnd.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::addr_of_mut!(colors) as isize);
            crate::icons::apply(hwnd, 1);
            colors.apply(hwnd);
            let panel = Panel { hwnd };
            for (i, label) in buttons.iter().enumerate() {
                panel.add(i + 1, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32);
            }
            panel.add(INPUT, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32);
            panel.add(STATUS, "STATIC", "", 0x80 | 0x4000 /* SS_NOPREFIX | SS_ENDELLIPSIS */);
            panel.add(LIST, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | WS_HSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32);
            colors.font(hwnd, GetDpiForWindow(hwnd));
            layout(hwnd);
            command(&panel, 0);
            ShowWindow(hwnd, SW_SHOW);
            SetTimer(hwnd, 1, 125, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                hover(&colors, &msg, hwnd);
                match msg.message {
                    m if msg.hwnd == hwnd && m == crate::style::msg() => {
                        crate::style::reload();
                        let new = Colors::new();
                        new.page.set(colors.page.get());
                        new.font.set(colors.font.take());
                        colors = new;
                        colors.apply(hwnd);
                        RedrawWindow(hwnd, null(), null_mut(), RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN);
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
        }
        if !previous.is_null() {
            SetThreadDpiAwarenessContext(previous);
        }
        if com >= 0 {
            CoUninitialize()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_groups_fit_at_minimum_width_and_high_dpi() {
        for dpi in [96, 120, 144, 168, 192, 240, 288] {
            let width = px(dpi, 760);
            for i in 0..6 {
                let end = button_x(i, width, dpi) + px(dpi, if i < 3 { 104 } else { 112 });
                assert!(end <= width - px(dpi, 20) + 1);
                if i < 5 {
                    assert!(end < button_x(i + 1, width, dpi));
                }
            }
        }
    }

    #[test]
    fn preserve_dark_accents_and_tone_down_bright_ones() {
        assert_eq!(primary(0x231001), 0x231001);
        assert_ne!(primary(0xffffff), 0xffffff);
    }
}
