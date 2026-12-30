//! State for the bar's foreground toggle and reversible show-desktop command.
use smooth_platform::{
    util::{hwnd, id},
    wins,
};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

pub fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }
}

pub fn top_windows() -> Vec<isize> {
    unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<isize>)).push(id(h)) };
        true.into()
    }
    let mut all = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
    }
    all
}

#[derive(Clone, Copy, Default)]
struct Focus {
    window: isize,
    full: bool,
}
impl Focus {
    fn current(previous: isize, last: Self) -> Self {
        let h = wins::root_owner(wins::foreground());
        let ours = h == 0 || wins::pid(hwnd(h)) == std::process::id();
        let window = if ours { previous } else { h };
        let full = wins::fullscreen(window).is_some() || (ours && last.window == window && last.full && !visible(window));
        Self { window, full }
    }
}

struct Saved {
    window: isize,
    pid: u32,
    zoomed: bool,
}

impl Saved {
    fn belongs(&self, target: isize) -> bool {
        target == 0 || unsafe { MonitorFromWindow(hwnd(self.window), MONITOR_DEFAULTTONEAREST).0 as isize == target }
    }
    fn capture(h: isize) -> Option<Self> {
        let w = hwnd(h);
        let pid = wins::pid(w);
        if pid == 0 || pid == std::process::id() || !visible(h) || !wins::on_taskbar(w) {
            return None;
        }
        unsafe {
            let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
            if !eligible(ex, &wins::class(w)) || crate::careydesk::clash_notice(h) {
                return None;
            }
            Some(Self { window: h, pid, zoomed: IsZoomed(w).as_bool() })
        }
    }
    fn valid(&self) -> bool {
        wins::pid(hwnd(self.window)) == self.pid
    }
}

#[derive(Default)]
enum Mode {
    #[default]
    Idle,
    Confirm(isize, Instant),
    Away {
        front: isize,
        windows: Vec<Saved>,
        since: Instant,
    },
}

#[derive(Default)]
struct Stack {
    monitor: isize,
    mode: Mode,
}

fn eligible(ex: WINDOW_EX_STYLE, class: &str) -> bool {
    ex.0 & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 == 0
        && !matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "SmoothShell" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow")
}

#[derive(Default)]
pub struct Desktop {
    stacks: std::collections::HashMap<isize, Stack>,
    peek: Option<isize>,
    hovered: Option<isize>,
    last: Focus,
    down: Option<(Focus, Instant)>,
}
impl Desktop {
    pub fn pending(&self) -> bool {
        self.stacks.values().any(Stack::pending)
    }
    pub fn armed(&self) -> bool {
        self.stacks.values().any(Stack::armed)
    }
    pub fn label(&self, monitor: isize) -> &'static str {
        self.stacks.get(&monitor).map_or("回桌面", Stack::label)
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for (&id, s) in &mut self.stacks {
            if Some(id) != self.peek {
                changed |= s.poll();
            }
        }
        changed
    }
    pub fn restore(&mut self) {
        self.peek = None;
        for s in self.stacks.values_mut() {
            s.restore();
        }
    }
    pub fn stale_preview(&mut self, hover: Option<isize>) {
        if self.peek != hover {
            self.end_peek();
        }
    }
    pub fn hover_changed(&mut self, target: Option<isize>) -> bool {
        if target == self.hovered {
            return false;
        }
        self.hovered = target;
        self.end_peek();
        true
    }
    pub fn end_peek(&mut self) {
        if let Some(id) = self.peek.take() {
            if let Some(s) = self.stacks.get_mut(&id) {
                s.restore();
            }
        }
    }
    pub fn preview(&mut self, id: isize, front: isize) {
        self.end_peek();
        let stack = self.stacks.entry(id).or_insert_with(|| Stack { monitor: id, ..Default::default() });
        if !stack.pending() {
            stack.toggle(front, false);
            if stack.pending() {
                self.peek = Some(id);
            }
        }
    }
    pub fn toggle(&mut self, id: isize, scope: smooth_core::config::DesktopScope, front: isize, full: bool) {
        let all = scope == smooth_core::config::DesktopScope::AllMonitors;
        let commit = self.peek.take();
        if commit == Some(id) && !all {
            return;
        }
        if let Some(other) = commit.filter(|&x| x != id) {
            if let Some(s) = self.stacks.get_mut(&other) {
                s.restore();
            }
        }
        let ids = if all { smooth_platform::util::monitors().into_iter().map(|m| m.id).collect() } else { vec![id] };
        self.poll();
        let restoring = ids.iter().any(|k| commit != Some(*k) && self.stacks.get(k).is_some_and(|s| matches!(s.mode, Mode::Away { .. })));
        for monitor in ids {
            let s = self.stacks.entry(monitor).or_insert_with(|| Stack { monitor, ..Default::default() });
            if restoring {
                s.restore();
            } else if commit != Some(monitor) {
                s.toggle(front, full && wins::fullscreen(front) == Some(monitor));
            }
        }
    }
    pub fn observe(&mut self, h: isize) {
        if wins::pid(hwnd(h)) != std::process::id() {
            self.last = Focus { window: h, full: wins::fullscreen(h).is_some() };
        }
    }
    pub fn press(&mut self, previous: isize) {
        self.down = Some((Focus::current(previous, self.last), Instant::now()));
    }
    pub fn take_focus(&mut self, previous: isize) -> (isize, bool, Instant) {
        let (f, at) = self.down.take().filter(|(_, t)| t.elapsed() < Duration::from_secs(3)).unwrap_or_else(|| (Focus::current(previous, self.last), Instant::now()));
        (f.window, f.full, at)
    }
}
impl Stack {
    pub fn pending(&self) -> bool {
        !matches!(self.mode, Mode::Idle)
    }
    pub fn armed(&self) -> bool {
        matches!(self.mode, Mode::Confirm(..))
    }
    pub fn label(&self) -> &'static str {
        match self.mode {
            Mode::Away { .. } => "回应用",
            Mode::Confirm(..) => "再点一次回桌面",
            Mode::Idle => "回桌面",
        }
    }
    pub fn reset(&mut self) -> bool {
        let changed = self.pending();
        self.mode = Mode::Idle;
        changed
    }
    pub fn poll(&mut self) -> bool {
        let h = wins::root_owner(wins::foreground());
        let reset = match &self.mode {
            Mode::Idle => false,
            Mode::Confirm(target, until) => Instant::now() >= *until || (*target != h && Saved::capture(h).is_some_and(|w| w.belongs(self.monitor))),
            Mode::Away { windows, since, .. } => {
                // Ignore activation changes caused by the asynchronous minimizations themselves.
                since.elapsed() > Duration::from_millis(450) && (Saved::capture(h).is_some_and(|w| w.belongs(self.monitor)) || !windows.iter().any(Saved::valid))
            }
        };
        reset && self.reset()
    }
    fn confirm(&mut self, front: isize, full: bool, now: Instant) -> bool {
        if full && !matches!(self.mode, Mode::Confirm(h, until) if h == front && now < until) {
            self.mode = Mode::Confirm(front, now + Duration::from_secs(3));
            return false;
        }
        true
    }
    pub fn restore(&mut self) {
        if matches!(self.mode, Mode::Away { .. }) {
            self.toggle(0, false);
        }
    }
    pub fn toggle(&mut self, front: isize, full: bool) {
        if let Mode::Away { .. } = self.mode {
            let Mode::Away { front, windows, .. } = std::mem::take(&mut self.mode) else { unreachable!() };
            // Restore from back to front, then explicitly return focus to the former foreground.
            for w in windows.iter().rev().filter(|w| w.valid()) {
                unsafe {
                    let _ = ShowWindowAsync(hwnd(w.window), if w.zoomed { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
                    let _ = SetWindowPos(hwnd(w.window), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_ASYNCWINDOWPOS | SWP_NOOWNERZORDER);
                }
            }
            if let Some(w) = windows.iter().find(|w| w.window == front && w.valid()) {
                wins::front(w.window);
            }
            return;
        }
        if !self.confirm(front, full, Instant::now()) {
            return;
        }
        let windows: Vec<_> = top_windows().into_iter().filter_map(Saved::capture).filter(|w| w.belongs(self.monitor)).collect();
        self.mode = Mode::Idle;
        if windows.is_empty() {
            return;
        }
        for w in &windows {
            if w.valid() {
                wins::minimize(w.window);
            }
        }
        self.mode = Mode::Away { front, windows, since: Instant::now() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repaint_does_not_rearm_peek_until_the_pointer_leaves() {
        let mut d = Desktop::default();
        assert!(d.hover_changed(Some(2)));
        assert!(!d.hover_changed(Some(2)));
        assert!(d.hover_changed(None));
        assert!(d.hover_changed(Some(2)));
    }
    #[test]
    fn screen_stacks_are_independent_and_skip_shell_and_topmost() {
        for flags in [WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE] {
            assert!(!eligible(flags, "App"));
        }
        assert!(!eligible(WINDOW_EX_STYLE(0), "WorkerW"));
        assert!(eligible(WINDOW_EX_STYLE(0), "App"));
        let mut d = Desktop::default();
        for id in [1, 2] {
            d.stacks.insert(id, Stack { monitor: id, mode: Mode::Away { front: 0, windows: vec![], since: Instant::now() } });
        }
        d.peek = Some(2);
        d.end_peek();
        assert_eq!(d.label(1), "回应用");
        assert_eq!(d.label(2), "回桌面");
        d.restore();
        assert!(!d.pending());
    }
    #[test]
    fn fullscreen_confirmation_belongs_to_one_window_and_expires() {
        let mut d = Stack::default();
        let t = Instant::now();
        assert!(d.confirm(1, false, t));
        assert!(!d.confirm(1, true, t));
        assert!(d.armed());
        assert!(!d.confirm(2, true, t));
        assert!(!d.confirm(2, true, t + Duration::from_secs(4)));
        assert!(d.confirm(2, true, t + Duration::from_secs(5)));
        d.mode = Mode::Away { front: 2, windows: vec![], since: t };
        assert_eq!(d.label(), "回应用");
        assert!(d.reset());
        assert_eq!(d.label(), "回桌面");
    }
}
