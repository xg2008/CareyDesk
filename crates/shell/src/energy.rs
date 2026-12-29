//! Power controls. Only a successful Windows command changes the deadline.
use crate::{
    acts::At,
    app::{App, Tick},
    state::*,
    ui::*,
    views::topic,
};
use smooth_core::{rect, Rect};
use smooth_platform::util;
use std::{os::windows::process::CommandExt, process::Command};
use windows::Win32::System::Power::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog {
    Restart,
    Off,
    Timer,
    Pick(usize),
    Warning,
}
impl Dialog {
    pub fn label(self) -> &'static str {
        match self {
            Self::Restart => "重启",
            Self::Off => "立刻关机",
            Self::Timer => "定时关机",
            Self::Pick(0) => "选择小时",
            Self::Pick(_) => "选择分钟",
            Self::Warning => "即将关机",
        }
    }
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Timer => (372., 252.),
            Self::Pick(i) => (372., if i == 0 { 264. } else { 300. }),
            _ => (356., 164.),
        }
    }
}
#[derive(Clone, Copy)]
pub enum Action {
    Coffee,
    Open(Dialog),
    Step(usize, i32),
    Set(usize, i32),
    Confirm(Dialog),
    Cancel,
    Delay,
}
pub struct Energy {
    values: [i32; 2],
    awake: bool,
    deadline: Option<i64>,
    monitor: isize,
    anchor: Rect,
    warned: bool,
    wheel: i32,
}
impl Default for Energy {
    fn default() -> Self {
        Self { values: [0, 30], awake: false, deadline: None, monitor: 0, anchor: rect(0., 0., 0., 0.), warned: false, wheel: 0 }
    }
}
fn seconds([h, m]: [i32; 2]) -> i64 {
    (h.clamp(0, 24) * 3600 + m.clamp(0, 59) * 60) as i64
}
fn warning(left: i64) -> bool {
    (1..=60).contains(&left)
}
fn delayed(left: i64) -> i64 {
    left.max(0) + 15 * 60
}
fn flags(on: bool) -> EXECUTION_STATE {
    if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    }
}
impl Energy {
    fn toggle(&mut self, set: impl FnOnce(EXECUTION_STATE) -> bool) -> bool {
        if !set(flags(!self.awake)) {
            return false;
        }
        self.awake ^= true;
        true
    }
    fn set(&mut self, i: usize, n: i32) {
        self.values[i] = n.clamp(0, [24, 59][i]);
    }
    pub fn scroll(&mut self, i: usize, d: i32) {
        self.wheel += d;
        self.set(i, self.values[i] + self.wheel / 120);
        self.wheel %= 120;
    }
}
fn shutdown(args: &[&str]) -> bool {
    if cfg!(test) || std::env::var_os("SMOOTH_TEST").is_some() {
        return false;
    }
    let Some(root) = std::env::var_os("SystemRoot") else { return false };
    Command::new(std::path::PathBuf::from(root).join("System32/shutdown.exe")).args(args).creation_flags(0x08000000).status().is_ok_and(|s| s.success())
}
impl App {
    pub fn power_action(&mut self, action: Action, at: At) {
        use Action::*;
        self.dirty |= topic::VIEW;
        let e = &mut self.st.energy;
        match action {
            Coffee => {
                if !e.toggle(|flags| unsafe { SetThreadExecutionState(flags).0 != 0 }) {
                    self.say("无法切换防休眠", "")
                }
            }
            Open(d) => {
                if self.panel() == Some(&What::Home) {
                    self.st.energy.anchor = at.from;
                    self.st.energy.monitor = at.monitor;
                }
                self.open(What::PowerDialog(d), Some(at.monitor), Some(self.st.energy.anchor));
            }
            Step(i, d) => e.set(i, e.values[i] + d),
            Set(i, v) => {
                e.set(i, v);
                self.power_action(Open(Dialog::Timer), at);
            }
            Confirm(d) if matches!(d, Dialog::Off | Dialog::Restart) => {
                if self.panel() != Some(&What::PowerDialog(d)) {
                    return;
                }
                self.close(false);
                if !shutdown(&[if d == Dialog::Restart { "/r" } else { "/s" }, "/t", "0"]) {
                    self.say("Windows 未执行电源操作", "请检查是否已有定时任务");
                }
            }
            Confirm(Dialog::Timer) | Delay | Cancel => {
                let now = util::now();
                let delay = match action {
                    Cancel => 0,
                    Delay => {
                        let Some(end) = e.deadline else { return };
                        delayed(end - now)
                    }
                    _ => {
                        let n = seconds(e.values);
                        if n == 0 {
                            return self.say("请至少选择 1 分钟", "");
                        }
                        n
                    }
                };
                if matches!(action, Cancel | Delay) {
                    if e.deadline.is_none() {
                        return;
                    }
                    if !shutdown(&["/a"]) {
                        return self.say("未能取消原定时", "请检查 Windows 关机状态");
                    }
                    e.deadline = None;
                } else if e.deadline.is_some() {
                    return;
                }
                if delay > 0 {
                    if !shutdown(&["/s", "/t", &delay.to_string()]) {
                        self.close(false);
                        return self.say("定时关机未设置成功", "请检查系统中是否有其他定时任务");
                    }
                    e.deadline = Some(util::now() + delay);
                    e.warned = false;
                }
                self.close(false);
                self.cancel(Tick::Shutdown);
                if delay > 0 {
                    self.say("已设置定时关机", "");
                    self.shutdown_tick()
                } else {
                    self.say("已取消定时关机", "")
                }
            }
            _ => {}
        }
    }
    pub fn shutdown_tick(&mut self) {
        let e = &mut self.st.energy;
        let Some(end) = e.deadline else { return };
        let left = end - util::now();
        if left <= 0 {
            e.deadline = None;
            if matches!(self.panel(), Some(What::PowerDialog(Dialog::Warning))) {
                self.close(false);
            }
            return;
        }
        if warning(left) && !e.warned {
            e.warned = true;
            let (monitor, anchor) = (e.monitor, e.anchor);
            if self.screen(monitor).is_some() {
                self.open_soft(What::PowerDialog(Dialog::Warning), monitor, anchor);
            } else {
                self.open(What::PowerDialog(Dialog::Warning), None, None);
            }
        }
        self.dirty |= topic::TIMER;
        self.later(Tick::Shutdown, if left > 60 { (left - 60).min(30) as u64 * 1000 } else { 1000 });
    }
}
pub fn footer(ui: &mut Ui, area: Rect) {
    let cells = area.columns(4, 6.);
    ui.button(cells[0], None, "☕ 防休眠", if ui.st.energy.awake { Kind::Primary } else { Kind::Normal }, Act::Energy(Action::Coffee));
    for ((d, glyph), r) in [(Dialog::Restart, g::RESTART), (Dialog::Timer, g::TIMER), (Dialog::Off, g::POWER)].into_iter().zip(&cells[1..]) {
        ui.button(*r, Some(glyph), d.label(), Kind::Normal, Act::Energy(Action::Open(d)));
        if d == Dialog::Off {
            let gem = rect(r.right() - 12., r.y + 5., 7., 7.);
            ui.p.fill_gradient(gem, 3.5, &[(0., smooth_core::color::rgb(0xffacb0)), (0.5, smooth_core::color::rgb(0xfc2441)), (1., smooth_core::color::rgb(0x820724))], false);
        }
    }
}
pub fn draw(ui: &mut Ui, d: Dialog) {
    let (e, c) = (&ui.st.energy, ui.c);
    let mut a = ui.p.area().inset(20., 18.);
    let mut head = a.cut_top(32.);
    ui.icon_button(head.cut_right(32.), g::CLOSE, "关闭", Act::Close);
    ui.text(d.label(), head, 18., 650, c.text);
    a.cut_top(12.);
    let mut foot = a.cut_bottom(36.);
    match d {
        Dialog::Pick(i) => {
            let n = [25, 60][i];
            let cols = if i == 0 { 5 } else { 10 };
            for v in 0..n {
                let r = rect(a.x + (v % cols) as f32 * a.w / cols as f32, a.y + (v / cols) as f32 * 36., a.w / cols as f32, 34.).inset(1., 1.);
                ui.button(r, None, &format!("{v:02}"), if v == e.values[i] { Kind::Primary } else { Kind::Normal }, Act::Energy(Action::Set(i, v)));
            }
        }
        Dialog::Timer => {
            for (i, mut col) in a.cut_top(76.).columns(2, 12.).into_iter().enumerate() {
                ui.center(["小时", "分钟"][i], col.cut_top(24.), 12., 500, c.dim);
                for (dir, delta) in [("−", -1), ("+", 1)] {
                    let r = if delta < 0 { col.cut_left(36.) } else { col.cut_right(36.) };
                    ui.button(r.inset(1., 5.), None, dir, Kind::Normal, Act::Energy(Action::Step(i, delta)));
                }
                ui.p.fill(col.inset(4., 0.), 10., c.raised);
                let text = format!("{:02}", e.values[i]);
                ui.center(&text, col, 25., 600, c.text);
                ui.spot(col, &text, 9., Act::Energy(Action::Open(Dialog::Pick(i))));
            }
            let now = util::now();
            let time = util::to_local(e.deadline.unwrap_or_else(|| now + seconds(e.values)));
            let day = match time.div_euclid(86400) - util::to_local(now).div_euclid(86400) {
                0 => "今天",
                1 => "明天",
                _ => "后天",
            };
            ui.center(&format!("预计 {day} {:02}:{:02} 关机", time / 3600 % 24, time / 60 % 60), a.cut_top(36.), 14., 600, c.text);
            ui.center("请提前保存工作，定时到期会强制关闭应用", a, 12., 400, c.dim);
            let (label, act) = if e.deadline.is_some() { ("取消定时", Action::Cancel) } else { ("确认定时", Action::Confirm(d)) };
            ui.button(foot, None, label, Kind::Primary, Act::Energy(act));
        }
        Dialog::Warning => {
            ui.text(&format!("还剩 {} 秒，请保存正在编辑的内容", e.deadline.map_or(60, |t| (t - util::now()).max(0))), a, 14., 500, c.text);
            ui.button(foot.cut_right(144.), None, "取消关机", Kind::Primary, Act::Energy(Action::Cancel));
            foot.cut_right(10.);
            ui.button(foot, None, "延后 15 分钟", Kind::Normal, Act::Energy(Action::Delay));
        }
        _ => {
            ui.text("请先保存工作，确认后将立即执行。", a, 14., 400, c.dim);
            ui.button(foot.cut_right(148.), None, &format!("确认{}", d.label()), Kind::Primary, Act::Energy(Action::Confirm(d)));
            foot.cut_right(10.);
            ui.button(foot, None, "取消", Kind::Normal, Act::Close);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_and_wheel() {
        let mut e = Energy::default();
        e.scroll(0, 120 * 40);
        e.scroll(1, 60);
        assert_eq!(e.values, [24, 30]);
        e.scroll(1, 60);
        assert_eq!(e.values, [24, 31]);
        assert_eq!(seconds([-1, -1]), 0);
        assert_eq!(seconds([1, 1]), 3660);
        assert_eq!(seconds([25, 60]), 89940);
    }
    #[test]
    fn last_minute() {
        assert!(!warning(61));
        assert!(warning(60));
        assert!(warning(1));
        assert!(!warning(0));
        assert_eq!(delayed(57), 957);
    }
    #[test]
    fn coffee() {
        let mut e = Energy::default();
        assert!(!e.toggle(|_| false));
        assert!(!e.awake);
        assert!(e.toggle(|v| v == ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED));
        assert!(e.awake);
        assert!(e.toggle(|v| v == ES_CONTINUOUS));
        assert!(!e.awake);
    }
}
