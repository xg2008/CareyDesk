//! Top-level, non-activating widget windows. Configure on the owning UI thread,
//! then call survive_show_desktop from the shell's heartbeat for enabled widgets.
use smooth_core::Rect;
use std::cell::Cell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_DISALLOW_PEEK, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::UI::Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Pass to CreateWindowExW. The redirection mode must be selected at creation.
pub const DESKTOP_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_NOREDIRECTIONBITMAP.0);
const SUBCLASS: usize = 1;

pub fn configure_desktop_window(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ((style | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0) as isize);
        let yes = 1i32;
        for attr in [DWMWA_EXCLUDED_FROM_PEEK, DWMWA_DISALLOW_PEEK] {
            let _ = DwmSetWindowAttribute(hwnd, attr, (&yes as *const i32).cast(), size_of_val(&yes) as u32);
        }
        let _ = SetWindowSubclass(hwnd, Some(widget_proc), SUBCLASS, 0);
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    }
}

// Only allow the safe WndProc helper to access the current, OS-supplied
// WINDOWPOS. Arbitrary LPARAM values supplied outside this dispatch are inert.
thread_local! { static ACTIVE_POS: Cell<isize> = const { Cell::new(0) }; }

unsafe extern "system" fn widget_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGING => {
                let old = ACTIVE_POS.replace(lp.0);
                enforce_bottom_on_pos_changing(lp);
                let result = DefSubclassProc(hwnd, msg, wp, lp);
                ACTIVE_POS.set(old);
                return result;
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_SYSCOMMAND if (wp.0 as u32 & 0xfff0) == SC_MINIMIZE => return LRESULT(0),
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(widget_proc), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

/// Idempotent inside WM_WINDOWPOSCHANGING after configure_desktop_window.
/// Do not force a reorder on ordinary moves/resizes that already preserve Z.
pub fn enforce_bottom_on_pos_changing(lparam: LPARAM) {
    if lparam.0 == 0 || ACTIVE_POS.get() != lparam.0 {
        return;
    }
    let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
    pos.flags |= SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if !pos.flags.contains(SWP_NOZORDER) {
        pos.hwndInsertAfter = HWND_BOTTOM;
    }
}

// Explorer may put DefView directly in Progman or in a separate WorkerW.
// Never attach to a wallpaper renderer or create/resize a monitor-sized host.
fn desktop() -> Option<HWND> {
    unsafe {
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return None;
        }
        let explorer = crate::wins::pid(shell);
        for class in [w!("Progman"), w!("WorkerW")] {
            let mut previous = None;
            while let Ok(root) = FindWindowExW(None, previous, class, None) {
                if crate::wins::pid(root) == explorer && FindWindowExW(Some(root), None, w!("SHELLDLL_DefView"), None).is_ok() {
                    return Some(root);
                }
                if previous == Some(root) {
                    break;
                }
                previous = Some(root);
            }
        }
        Some(shell)
    }
}

/// Repair the Show Desktop transition and Explorer restarts. Call only for a
/// widget intended to be visible. Avoid shuffling adjacent widgets every tick.
pub fn survive_show_desktop(hwnd: HWND) {
    let Some(root) = desktop() else {
        return;
    };
    unsafe {
        let fg = GetAncestor(GetForegroundWindow(), GA_ROOT);
        if IsIconic(hwnd).as_bool() || (!IsWindowVisible(hwnd).as_bool() && (fg == root || fg == GetShellWindow())) {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        // HWND_BOTTOM can put a tool window behind the raised desktop. Find
        // the slot immediately above DefView and below the last normal app.
        let mut cursor = root;
        for _ in 0..64 {
            let Ok(prev) = GetWindow(cursor, GW_HWNDPREV) else {
                return;
            };
            if prev == hwnd {
                return;
            }
            if crate::wins::pid(prev) == std::process::id() && GetWindowSubclass(prev, Some(widget_proc), SUBCLASS, None).as_bool() {
                cursor = prev;
                continue;
            }
            let after = if GetWindowLongPtrW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 { HWND_TOP } else { prev };
            let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
            return;
        }
    }
}

/// Snap the top-left corner relative to this monitor's work area, in the
/// caller's units. Oversize widgets stay reachable at the top/left edge.
pub fn snap_widget_rect(x: f32, y: f32, w: f32, h: f32, work_area: Rect, grid: f32) -> (f32, f32) {
    let axis = |p: f32, size: f32, start: f32, span: f32| {
        let offset = if p.is_finite() { p - start } else { 0.0 };
        let snapped = if grid.is_finite() && grid > 0.0 { (offset / grid).round() * grid } else { offset };
        start + snapped.clamp(0.0, (span - size.max(0.0)).max(0.0))
    };
    (axis(x, w, work_area.x, work_area.w), axis(y, h, work_area.y, work_area.h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;
    #[test]
    fn monitor_local_grid_and_clamped_edges() {
        let area = rect(-1803.0, 41.0, 1600.0, 900.0);
        assert_eq!(snap_widget_rect(-1789.0, 59.0, 100.0, 80.0, area, 10.0), (-1793.0, 61.0));
        assert_eq!(snap_widget_rect(-1999.0, 1500.0, 100.0, 83.0, area, 16.0), (-1803.0, 858.0));
        assert_eq!(snap_widget_rect(100.0, 48.0, 1800.0, 1200.0, area, 0.0), (-1803.0, 41.0));
        assert_eq!(snap_widget_rect(-1789.0, 59.0, 100.0, 80.0, area, 0.0), (-1789.0, 59.0));
    }

    #[test]
    fn native_widget_rejects_topmost_without_showing() {
        unsafe {
            for initial in [WS_EX_APPWINDOW, DESKTOP_EX_STYLE] {
                let hwnd = CreateWindowExW(initial, w!("STATIC"), None, WS_POPUP, 0, 0, 16, 16, None, None, None, None).unwrap();
                configure_desktop_window(hwnd);
                let positioned = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
                let style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
                let visible = IsWindowVisible(hwnd).as_bool();
                DestroyWindow(hwnd).unwrap();
                positioned.unwrap();
                let required = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | (initial & WS_EX_NOREDIRECTIONBITMAP);
                assert!(style.contains(required), "actual {style:?}, expected {required:?}");
                assert_eq!((style & (WS_EX_APPWINDOW | WS_EX_TOPMOST)).0, 0);
                assert!(!visible);
            }
        }
    }

    #[test]
    fn z_order_change_is_nonactivating() {
        let mut pos = WINDOWPOS { hwndInsertAfter: HWND_TOPMOST, ..Default::default() };
        let lp = LPARAM((&mut pos as *mut WINDOWPOS) as isize);
        ACTIVE_POS.set(lp.0);
        enforce_bottom_on_pos_changing(lp);
        ACTIVE_POS.set(0);
        assert_eq!(pos.hwndInsertAfter, HWND_BOTTOM);
        assert!(pos.flags.contains(SWP_NOACTIVATE));
    }
}
