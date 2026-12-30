//! Bridge-backed GDI surfaces shared by the setup, command-line errors and tools.
//! Use straight sRGB from the shell and convert to COLORREF only at this boundary.
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub frost: bool,
    pub dark: bool,
    pub bg: u32,
    pub edge: u32,
    pub well: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
}
fn parse(s: &str) -> Option<Theme> {
    let json: serde_json::Value = serde_json::from_str(s).ok()?;
    let m = &json["material"];
    let color = |key: &str| {
        let v = m[key].as_str()?.strip_prefix('#')?;
        if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some(u32::from_str_radix(&v[..6], 16).ok()?.swap_bytes() >> 8)
    };
    Some(Theme {
        frost: m["id"] == "translucent_frost",
        dark: m["dark"].as_bool()?,
        bg: color("surfaceRgba")?,
        edge: color("borderBottomRgba")?,
        well: color("recessedWellRgba")?,
        accent: color("accentRgba")?,
        text: color("textPrimaryRgba")?,
        dim: color("textSecondaryRgba")?,
    })
}
pub fn read() -> Option<Theme> {
    let root = std::env::var_os("SMOOTH_HOME").map(PathBuf::from).or_else(|| std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join("CareyDesk")))?;
    parse(&std::fs::read_to_string(root.join("ui-bridge.json")).ok()?)
}
fn theme() -> Theme {
    // First install may run before the shell has ever produced its bridge.
    read().unwrap_or(Theme { frost: false, dark: false, bg: 0xffffff, edge: 0xdbd0c9, well: 0xf1e9e4, accent: 0xad5933, text: 0x362922, dim: 0x554943 })
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// # Safety
/// h is a live dialog owned by the calling thread.
pub unsafe fn frame(h: HWND, t: Theme) {
    for (attr, v) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, t.dark as u32), (DWMWA_CAPTION_COLOR, t.bg), (DWMWA_TEXT_COLOR, t.text), (DWMWA_BORDER_COLOR, t.edge), (DWMWA_WINDOW_CORNER_PREFERENCE, 2)] {
        DwmSetWindowAttribute(h, attr as u32, (&v as *const u32).cast(), 4);
    }
}
thread_local! {static COLORS:std::cell::Cell<Option<Theme>>=const{std::cell::Cell::new(None)};}
/// # Safety
/// Pass only parameters received by the dialog procedure.
pub unsafe fn skin(h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
    if m == WM_INITDIALOG {
        let t = theme();
        COLORS.set(Some(t));
        frame(h, t);
        for id in [1, 2, 6, 7, 12, 30] {
            let b = GetDlgItem(h, id);
            if !b.is_null() {
                let old = GetWindowLongW(b, GWL_STYLE);
                SetWindowLongW(b, GWL_STYLE, (old & !BS_TYPEMASK) | BS_OWNERDRAW);
            }
        }
        for id in [11, 20, 21, 22, 23, 24, 31, 50] {
            let ctl = GetDlgItem(h, id);
            if !ctl.is_null() {
                SetWindowTheme(ctl, if t.dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, null());
            }
        }
    }
    let t = COLORS.get()?;
    match m {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let bg = if m == WM_CTLCOLOREDIT || m == WM_CTLCOLORLISTBOX { t.well } else { t.bg };
            SetTextColor(dc, if m == WM_CTLCOLORDLG || IsWindowEnabled(l as _) != 0 { t.text } else { t.dim });
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            Some(GetStockObject(DC_BRUSH) as isize)
        }
        WM_DRAWITEM if l != 0 => {
            let d = &*(l as *const DRAWITEMSTRUCT);
            if d.CtlType != ODT_BUTTON {
                return None;
            }
            let dc = d.hDC;
            let saved = SaveDC(dc);
            let hot = d.itemState & ODS_SELECTED != 0;
            let primary = matches!(d.CtlID, 1 | 6) && d.itemState & ODS_DISABLED == 0;
            let r = d.rcItem;
            let radius = (r.bottom - r.top) / 2;
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(DC_PEN));
            SetDCBrushColor(
                dc,
                if hot {
                    t.text
                } else if primary {
                    t.accent
                } else {
                    t.well
                },
            );
            SetDCPenColor(dc, if d.itemState & ODS_FOCUS != 0 { t.accent } else { t.edge });
            RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
            let mut text = [0; 256];
            GetWindowTextW(d.hwndItem, text.as_mut_ptr(), 256);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if hot || primary {
                    t.bg
                } else if d.itemState & ODS_DISABLED != 0 {
                    t.dim
                } else {
                    t.text
                },
            );
            DrawTextW(dc, text.as_ptr(), -1, &mut d.rcItem.clone(), DT_SINGLELINE | DT_CENTER | DT_VCENTER);
            RestoreDC(dc, saved);
            Some(1)
        }
        _ => None,
    }
}
struct Prompt<'a> {
    choice: Option<(&'a str, &'a str, &'a str)>,
    body: *const u16,
    title: *const u16,
    flags: u32,
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        let prompt = &*(l as *const Prompt);
        SetWindowTextW(h, prompt.title);
        let buttons: &[(i32, &str)] = if let Some((first, second, _)) = prompt.choice {
            &[(101, first), (102, second), (IDCANCEL, "取消")]
        } else {
            match prompt.flags & 15 {
                MB_YESNO => &[(IDYES, "是"), (IDNO, "否")],
                MB_YESNOCANCEL => &[(IDYES, "是"), (IDNO, "否"), (IDCANCEL, "取消")],
                MB_RETRYCANCEL => &[(IDRETRY, "重试"), (IDCANCEL, "取消")],
                _ => &[(IDOK, "确定")],
            }
        };
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let k = |v: i32| v * GetDpiForWindow(h) as i32 / 96;
        let font = CreateFontW(-k(15), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei UI"));
        SetWindowLongPtrW(h, GWLP_USERDATA, font as isize);
        let child = |class, title, id, x, y, width, height, style| {
            let b = CreateWindowExW(0, class, title, WS_VISIBLE | WS_CHILD | style, x, y, width, height, h, id as isize as _, GetModuleHandleW(null()), null());
            SendMessageW(b, WM_SETFONT, font as usize, 1);
            b
        };
        let extra = if let Some((_, _, verify)) = prompt.choice {
            child(w!("BUTTON"), wide(verify).as_ptr(), 21, k(20), r.bottom - k(94), r.right - k(40), k(28), WS_TABSTOP | BS_AUTOCHECKBOX as u32);
            k(40)
        } else {
            0
        };
        child(w!("EDIT"), prompt.body, 50, k(20), k(18), r.right - k(40), r.bottom - k(93) - extra, ES_MULTILINE as u32 | ES_READONLY as u32 | WS_VSCROLL | ES_AUTOVSCROLL as u32);
        let mut focus = null_mut();
        for (n, &(id, label)) in buttons.iter().rev().enumerate() {
            let b = child(w!("BUTTON"), wide(label).as_ptr(), id, r.right - k(18 + 115 * (n as i32 + 1)), r.bottom - k(56), k(105), k(37), WS_TABSTOP | BS_OWNERDRAW as u32);
            if n == 0 {
                focus = b;
            }
        }
        skin(h, m, w, l);
        SetFocus(focus);
        return 0;
    }
    if let Some(x) = skin(h, m, w, l) {
        return x;
    }
    match m {
        WM_COMMAND if matches!(w & 65535, 101 | 102) => {
            let all = IsDlgButtonChecked(h, 21) == BST_CHECKED;
            EndDialog(h, (w & 65535) as isize | ((all as isize) << 16));
            1
        }
        WM_COMMAND if matches!((w & 65535) as i32, IDOK | IDYES | IDNO | IDCANCEL | IDRETRY) => {
            EndDialog(h, (w & 65535) as isize);
            1
        }
        WM_CLOSE => {
            EndDialog(h, IDCANCEL as isize);
            1
        }
        WM_DESTROY => {
            DeleteObject(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            0
        }
        _ => 0,
    }
}
/// # Safety
/// The owner must be a valid HWND or null. Text and title must be nul-terminated
/// UTF-16 strings that remain alive until the synchronous modal call returns.
pub unsafe fn message(owner: HWND, body: *const u16, title: *const u16, flags: u32) -> i32 {
    show(owner, Prompt { body, title, flags, choice: None })
}
/// # Safety
/// Pass a live owner or null. Cancel never maps to a file operation.
pub unsafe fn conflict(owner: HWND, title: &str, body: &str, skip: &str, replace: &str, verify: &str) -> (i32, bool) {
    let result = show(owner, Prompt { body: wide(body).as_ptr(), title: wide(title).as_ptr(), flags: 0, choice: Some((skip, replace, verify)) });
    (result & 65535, result > 0 && result & 65536 != 0)
}
unsafe fn show(owner: HWND, prompt: Prompt<'_>) -> i32 {
    #[repr(C, align(4))]
    struct Template {
        dialog: DLGTEMPLATE,
        extra: [u16; 3],
    }
    let data = Template {
        dialog: DLGTEMPLATE {
            style: WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32,
            dwExtendedStyle: 0,
            cdit: 0,
            x: 0,
            y: 0,
            cx: 286,
            cy: if prompt.choice.is_some() { 155 } else { 118 },
        },
        extra: [0; 3],
    };
    DialogBoxIndirectParamW(GetModuleHandleW(null()), &data.dialog, owner, Some(proc), (&prompt as *const Prompt) as isize) as i32
}
#[test]
fn bridge_uses_colorref_and_rejects_partial_tokens() {
    let s = r##"{"material":{"dark":false,"surfaceRgba":"#FFFFFFFF","borderBottomRgba":"#D4D9E2B8","recessedWellRgba":"#E4E9F1FF","accentRgba":"#3359ADFF","textPrimaryRgba":"#222936FF","textSecondaryRgba":"#434955FF"}}"##;
    assert_eq!(parse(s).unwrap().accent, 0xad5933);
    assert!(parse(&s.replace("3359ADFF", "bad")).is_none());
}
