#![windows_subsystem = "windows"]
// wiztree [X:]  Disk usage treemap: NTFS MFT, or a directory walk on ReFS and other file systems (the same reader as rs-du, from winrust-common).
// Click a folder: go in. Right click / Backspace: up. Click a file: show it in Explorer. Tab: next drive. F5: rescan. Esc: quit.
// shortcuts: one level of the tree at a time, expand Other to see smaller entries; a folder's own index size is not counted (see common/src/mft.rs).
// limitations: on the directory-walk path hard links count per entry, ReFS block clones can push allocated totals above physical usage,
// inaccessible folders are skipped and reported in the status line, and on NTFS attribute lists are not followed
// (extension records found in the MFT are merged; data outside the read MFT range can be missed).
mod layout;
mod scan;
mod ui;

use std::ptr::{null, null_mut};
use ui::{proc, rescan, title_bar};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn main() {
    unsafe {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let drive = args.iter().find(|a| a.len() == 2 && a.ends_with(':')).and_then(|a| a.chars().next()).filter(char::is_ascii_alphabetic).map_or('C', |c| c.to_ascii_uppercase());
        SetProcessDPIAware();
        let (inst, class) = (GetModuleHandleW(null()), wide("CareyDisk"));
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(proc), cbClsExtra: 0, cbWndExtra: 0, hInstance: inst, hIcon: LoadIconW(inst, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let p = winrust_common::place::centered(1280, 800);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("CareyDisk").as_ptr(), WS_OVERLAPPEDWINDOW, p.x, p.y, p.w, p.h, null_mut(), null_mut(), inst, null());
        winrust_common::icons::apply(hwnd, 1);
        title_bar(hwnd);
        ShowWindow(hwnd, winrust_common::window_memory::restore(hwnd, "wiztree"));
        rescan(hwnd, drive);
        let mut m: MSG = std::mem::zeroed();
        while winrust_common::msg::next(&mut m) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{layout::*, ui, ui::footer_hint};
    use windows_sys::Win32::Foundation::RECT;
    use winrust_common::mft::*;

    #[test]
    fn back_restores_overflow_page_and_invalidates_old_targets() {
        let mut a = App { cur: ROOT, ..Default::default() };
        a.cells.push((RECT { left: 10, top: 10, right: 40, bottom: 40 }, OTHER));
        assert_eq!(a.hit((20 << 16) | 20), Some(0));
        assert_eq!(a.hit((20 << 16) | 40), None);
        a.enter(OTHER);
        assert!(a.cells.is_empty());
        a.enter(OTHER);
        a.enter(42);
        assert_eq!((a.cur, a.offset), (42, 0));
        a.page = Some(Page::default());
        a.back();
        assert!(a.page.is_none());
        assert_eq!((a.cur, a.offset), (ROOT, 598));
        a.back();
        assert_eq!((a.cur, a.offset), (ROOT, 299));
        a.back();
        a.back();
        assert_eq!((a.cur, a.offset), (ROOT, 0));
    }

    #[test]
    fn overflow_preserves_bytes_and_reaches_each_child_once() {
        for count in [0, 1, 299, 300, 301, 599, 600, 3939] {
            let t = build((0..count).map(|i| (100 + i, Rec {
                parent: ROOT, name: i.to_string(), dir: false, alloc: u64::from(i + 1), logical: 0,
            })).collect());
            let mut seen = std::collections::HashSet::new();
            let mut bytes = t.tot.get(&ROOT).copied().unwrap_or_default();
            loop {
                let v = page(&t, ROOT, seen.len());
                assert!(v.items.len() <= MAX_CELLS);
                assert!(v.items.windows(2).all(|w| w[0].1 >= w[1].1));
                assert_eq!(v.items.iter().map(|i| i.1).sum::<u64>(), bytes);
                assert_eq!(v.count > 0, count as usize - seen.len() > MAX_CELLS);
                for (id, size) in v.items {
                    if id != OTHER { assert!(seen.insert(id)); bytes -= size; }
                }
                assert_eq!(bytes, v.rest);
                if v.count == 0 { break; }
            }
            assert_eq!(seen.len(), count as usize);
        }
    }

    #[test]
    fn treemap_fills_the_rect_and_keeps_size_ratios() {
        let items = [(1, 600), (2, 300), (3, 200), (4, 100), (5, 100)];
        let cells = squarify(&items, (0.0, 0.0, 400.0, 300.0));
        assert_eq!(cells.len(), 5);
        let a = |id: u32| {
            let r = cells.iter().find(|c| c.0 == id).unwrap().1;
            (r[2] - r[0]) * (r[3] - r[1])
        };
        let total: f64 = (1..=5).map(a).sum();
        assert!((total - 120_000.0).abs() < 1.0, "area {total}");
        assert!((a(1) / a(2) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn scan_issues_are_shown_in_status() {
        assert_eq!(ui::issue_status(&[]), "");
        let one = ScanIssue { path: r"X:\locked".into(), kind: IssueKind::Open, code: 5 };
        assert!(ui::issue_status(std::slice::from_ref(&one)).contains(r"X:\locked"));
        let two = ui::issue_status(&[one, ScanIssue { path: r"X:\x".into(), kind: IssueKind::List, code: 2 }]);
        assert!(two.contains(r"X:\locked") && two.ends_with("(+1)"), "{two}");
    }

    #[test]
    fn footer_keeps_scan_warnings_visible() {
        assert_eq!(ui::footer_text("", None, || "hint".into()), "hint");
        assert_eq!(ui::footer_text("Could not open X:\\locked", None, || "hint".into()), "Could not open X:\\locked");
        assert_eq!(ui::footer_text("warn", Some("hover".into()), || "hint".into()), "hover");
    }

    #[test]
    fn footer_hint_follows_configured_shortcuts() {
        use winrust_common::shortcuts::{Action, NONE, Shortcut};
        let def = footer_hint(Action::DiskUp.default(), Action::DiskNextDrive.default(), Action::DiskRefresh.default());
        assert!(def.contains("Backspace") && def.contains("Tab") && def.contains("F5"), "{def}");
        let custom = footer_hint(Shortcut::new(0, b'U' as u32), NONE, Shortcut::new(winrust_common::shortcuts::MOD_CONTROL, b'R' as u32));
        assert!(custom.contains("U") && !custom.contains("Tab") && !custom.contains("none") && custom.contains("Ctrl+R"), "{custom}");
        let all_off = footer_hint(NONE, NONE, NONE);
        assert!(!all_off.contains("Backspace") && !all_off.contains("Tab") && !all_off.contains("F5") && !all_off.contains("none"), "{all_off}");
    }
}
