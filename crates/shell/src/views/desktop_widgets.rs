//! Shared by the desktop windows and the offscreen gallery. All positions are DIPs.
use super::{bar, home, player, topic};
use crate::{state::*, ui::*};
use smooth_core::{
    color::rgb,
    config::{DesktopWidgetKind as Widget, DesktopWidgetPlacement, WidgetSize},
    date::{minutes, Date},
    rect, Rect,
};
use smooth_platform::media::Cmd;
use std::{f32::consts::TAU, rc::Rc};

pub fn name(kind: Widget) -> &'static str {
    match kind {
        Widget::Clock => "时钟",
        Widget::Weather => "天气",
        Widget::PerfRings => "性能环",
        Widget::Music => "音乐",
        Widget::Calendar => "日历",
        Widget::Todo => "待办",
        Widget::Countdown => "倒计时",
    }
}
pub fn change(kind: Widget, f: impl Fn(&mut DesktopWidgetPlacement) + 'static) -> Act {
    Act::Set(Rc::new(move |c| {
        if let Some(item) = c.widgets.items.iter_mut().find(|w| w.kind == kind) {
            f(item)
        }
    }))
}
pub fn topics(kind: Widget) -> u32 {
    match kind {
        Widget::Clock | Widget::Countdown => topic::CLOCK,
        Widget::Calendar => topic::AGENDA | topic::CLOCK,
        Widget::Todo => topic::LISTS | topic::CLOCK,
        Widget::Weather => topic::WEATHER,
        Widget::PerfRings => topic::STATS,
        Widget::Music => topic::MEDIA | topic::LYRICS,
    }
}
pub fn size(kind: Widget, size: WidgetSize) -> (f32, f32) {
    let calendar = kind == Widget::Calendar;
    match size {
        WidgetSize::Small => (216.0, 144.0),
        WidgetSize::Medium => (288.0, if calendar { 276.0 } else { 192.0 }),
        WidgetSize::Large => (
            360.0,
            match kind {
                Widget::Calendar => 336.0,
                Widget::Music | Widget::Todo => 300.0,
                Widget::Countdown => 264.0,
                _ => 252.0,
            },
        ),
    }
}

pub fn days(today: Date, target: &str) -> Option<i64> {
    let date = Date::parse(target)?;
    (date.y > 0 && date.y <= 9999 && date.key() == target).then(|| date.days() - today.days())
}

fn weekday(day: Date) -> &'static str {
    ["一", "二", "三", "四", "五", "六", "日"][day.weekday()]
}

pub fn draw(ui: &mut Ui, kind: Widget, size: WidgetSize) {
    let s = ui.p.area().w / 288.0;
    let a = ui.p.area().inset(18.0 * s, 14.0 * s);
    match kind {
        Widget::Clock => clock(ui, a, s),
        Widget::Weather => weather(ui, a, s),
        Widget::PerfRings => performance(ui, a, s),
        Widget::Music => music(ui, a, s),
        Widget::Calendar => calendar(ui, a, s, size),
        Widget::Todo => todos(ui, a, s),
        Widget::Countdown => countdown(ui, a, s),
    }
}

fn clock(ui: &Ui, mut a: Rect, s: f32) {
    let (st, c) = (ui.st, ui.c);
    let day = st.today();
    let time = minutes(st.now);
    let date = format!("{} 月 {} 日    星期{}", day.m, day.d, weekday(day));
    if !st.cfg.widgets.clock_analog {
        let mut row = a.center(a.w, 118.0 * s);
        ui.center(&st.clock(time), row.cut_top(86.0 * s), if st.h24() { 64.0 * s } else { 45.0 * s }, 550, c.text);
        ui.center(&date, row, 17.0 * s, 500, c.dim);
        return;
    }
    ui.center(&date, a.cut_bottom(28.0 * s), 16.0 * s, 500, c.dim);
    let (x, y, r) = (a.cx(), a.cy(), a.h * 0.46);
    ui.p.circle(x, y, r, c.card);
    let point = |turn: f32, len: f32| {
        let (sin, cos) = (turn * TAU).sin_cos();
        (x + r * sin * len, y - r * cos * len)
    };
    for i in 0..60 {
        let t = i as f32 / 60.0;
        let major = i % 5 == 0;
        ui.p.line(point(t, if major { 0.80 } else { 0.88 }), point(t, 0.94), if major { 2.0 } else { 1.0 }, if major { c.text } else { c.faint });
    }
    ui.p.line((x, y), point(time as f32 / 720.0, 0.53), 4.0 * s, c.text);
    ui.p.line((x, y), point(time as f32 / 60.0, 0.74), 2.5 * s, c.accent);
    ui.p.circle(x, y, 3.4 * s, c.accent);
}

fn weather(ui: &mut Ui, mut a: Rect, s: f32) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else {
        ui.p.icon(g::SUN, a.cut_top(a.h * 0.55), 34.0 * s, c.accent);
        let msg = if st.cfg.weather.town.is_none() { "点击设置城市" } else { "等待天气更新" };
        ui.center(msg, a, 15.0 * s, 500, c.text);
        ui.spot(a, msg, 10.0, Act::Open(What::Settings(Page::Feeds)));
        return;
    };
    let mut top = a.cut_top(30.0 * s);
    ui.p.icon(g::PLACE, top.cut_left(22.0 * s), 14.0 * s, c.accent);
    ui.text(st.cfg.weather.town.as_ref().map_or("天气", |t| &t.name), top, 17.0 * s, 550, c.text);
    let deg = |v| bar::degrees(st, v);
    let mut info = a.cut_bottom(32.0 * s);
    ui.text(&format!("体感 {}", deg(w.feels)), info.cut_left(a.w * 0.42), 16.0 * s, 400, c.dim);
    if let Some((_, lo, hi, _)) = w.days.first() {
        ui.right(&format!("↑ {}    ↓ {}", deg(*hi), deg(*lo)), info, 16.0 * s, 500, c.text);
    }
    ui.center(bar::sky_glyph(w.sky, w.day), a.cut_right(a.w * 0.42), 56.0 * s, 400, c.text);
    ui.text(&deg(w.temp), a, 60.0 * s, 550, c.text);
}

fn performance(ui: &mut Ui, mut a: Rect, s: f32) {
    let (stats, c) = (&ui.st.stats, ui.c);
    let mem = stats.mem_used as f32 / stats.mem_total.max(1) as f32;
    let busy = stats.disks.iter().map(|d| d.busy).fold(0.0, f32::max);
    ui.text("实时负载", a.cut_top(30.0 * s), 17.0 * s, 600, c.text);
    let width = a.w / 3.0;
    use smooth_core::i18n::tr;
    let tools = &ui.st.cfg.tools;
    let tasks = || tools.enable_task_manager.then(|| (if tools.use_argus { "任务管理器（Argus）" } else { tr("Task Manager (CareyTaskMgr)") }, Act::TaskManager));
    let disk = tools.enable_disk_tools.then(|| (tr("Disk usage (CareyDisk)"), Act::DiskAnalyzer));
    for (label, v, color, action) in [("CPU", stats.cpu, c.accent, tasks()), ("内存", mem, rgb(0x55cba0), tasks()), ("磁盘", busy, rgb(0xf5aa63), disk)] {
        let mut col = a.cut_left(width);
        if let Some((title, act)) = action {
            ui.spot(col, title, 8.0, act);
        }
        ui.center(label, col.cut_bottom(32.0 * s), 15.0 * s, 450, c.dim);
        ui.p.ring(col.cx(), col.cy(), width * 0.39, 6.0 * s, v, color, c.track);
        ui.center(&format!("{:.0}%", 100.0 * v), col, 16.0 * s, 600, c.text);
    }
}

fn music(ui: &mut Ui, mut a: Rect, s: f32) {
    let (st, c) = (ui.st, ui.c);
    let tint = bar::music_color(st);
    ui.p.fill_gradient(ui.p.area(), 22.0, &[(0.0, tint.alpha(0.27)), (1.0, tint.alpha(0.02))], true);
    let Some(t) = &st.track else {
        ui.p.icon(g::HEADPHONES, a.cut_top(a.h * 0.6), 32.0 * s, c.accent);
        ui.center("暂无播放", a, 16.0 * s, 500, c.dim);
        return;
    };
    let side = if s > 1.0 { 110.0 } else { 72.0 * s };
    let mut row = a.cut_top(side);
    player::cover(ui, row.cut_left(side), 12.0 * s, 0.0);
    row.cut_left(12.0 * s);
    ui.text(&t.title, row.cut_top(39.0 * s), 18.0 * s, 600, c.text);
    ui.text(&t.artist, row, 15.0 * s, 400, c.dim);
    let keys = a.cut_bottom((40.0 * s).max(32.0));
    let lyric = st.current_lyric_line().and_then(|l| l.text.lines().next()).unwrap_or_else(|| player::caption(st));
    let font = 15.0 * s;
    ui.center(lyric, a, (font * a.w / ui.p.measure(lyric, font, 450).max(a.w)).max(11.0), 450, c.text);
    home::transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
}

fn calendar(ui: &Ui, mut a: Rect, s: f32, size: WidgetSize) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let agenda = st.agenda(today);
    let first = agenda.first().map_or("今日暂无日程", |e| &e.2);
    if size == WidgetSize::Small {
        ui.center(&format!("{} 月   星期{}", today.m, weekday(today)), a.cut_top(26.0), 14.0, 500, c.accent);
        ui.center(first, a.cut_bottom(26.0), 13.0, 450, c.dim);
        ui.center(&today.d.to_string(), a, 46.0, 600, c.text);
        return;
    }
    ui.text(&format!("{} 年 {} 月", today.y, today.m), a.cut_top(30.0 * s), 17.0 * s, 600, c.text);
    ui.text(first, a.cut_bottom(26.0 * s), 13.0 * s, 400, c.dim);
    let start = Date::new(today.y, today.m, 1).week_start(st.cfg.general.week_starts_monday);
    let (w, h) = (a.w / 7.0, a.h / 7.0);
    for i in 0..49 {
        let cell = rect(a.x + (i % 7) as f32 * w, a.y + (i / 7) as f32 * h, w, h);
        let day = start.add(i - 7);
        if i < 7 {
            ui.center(weekday(day), cell, 12.0 * s, 500, c.dim);
            continue;
        }
        if day.m != today.m {
            continue;
        }
        if day == today {
            ui.p.circle(cell.cx(), cell.cy(), h * 0.49, c.accent);
        }
        let ink = if day == today { c.on_accent } else { c.text };
        ui.center(&day.d.to_string(), cell, 13.0 * s, 500, ink);
        if !st.agenda(day).is_empty() {
            ui.p.circle(cell.cx(), cell.bottom() - 3.0 * s, 1.6 * s, if day == today { ink } else { c.accent });
        }
    }
}

fn todos(ui: &mut Ui, mut a: Rect, s: f32) {
    let (st, c) = (ui.st, ui.c);
    let mut title = a.cut_top(32.0 * s);
    ui.right(&format!("{} / {}", st.todos.iter().filter(|t| t.done).count(), st.todos.len()), title.cut_right(86.0 * s), 15.0 * s, 500, c.dim);
    ui.text("待办", title, 18.0 * s, 600, c.text);
    if st.todos.is_empty() {
        ui.center("暂无待办", a, 16.0 * s, 450, c.dim);
    }
    let count = (a.h / (32.0 * s).max(26.0)).floor() as usize;
    let h = a.h / count as f32;
    for (idx, t) in st.todos.iter().take(count).enumerate() {
        let mut row = a.cut_top(h);
        ui.spot(row, &t.text, 8.0, Act::TodoDone(idx));
        let check = row.cut_left(26.0 * s);
        if t.done {
            ui.p.circle(check.cx(), check.cy(), 9.0 * s, c.accent);
            ui.p.icon(g::CHECK, check, 11.0 * s, c.on_accent);
        } else {
            ui.p.arc(check.cx(), check.cy(), 8.0 * s, 1.4, 0.0, 1.0, c.dim);
        }
        row.cut_left(6.0 * s);
        ui.text(&t.text, row, 15.0 * s, 450, if t.done { c.faint } else { c.text });
    }
}

fn countdown(ui: &mut Ui, mut a: Rect, s: f32) {
    let (st, c) = (ui.st, ui.c);
    let mut items = st.cfg.widgets.countdowns.iter().filter_map(|item| Some((days(st.today(), &item.target_date)?, item))).collect::<Vec<_>>();
    items.sort_by_key(|(d, _)| (*d < 0, d.abs()));
    let Some(&(n, item)) = items.first() else {
        ui.p.icon(g::TIMER, a.cut_top(a.h * 0.55), 32.0 * s, c.accent);
        let label = "点击打开设置添加倒计时";
        ui.center(label, a, 15.0 * s, 500, c.text);
        ui.spot(a, label, 10.0, Act::Open(What::Settings(Page::Widgets)));
        return;
    };
    let mut row = a.cut_top(32.0 * s);
    ui.p.icon(g::TIMER, row.cut_left(28.0 * s), 16.0 * s, c.accent);
    ui.text(&item.title, row, 18.0 * s, 600, c.text);
    if s > 1.0 {
        for &(d, other) in items.iter().skip(1).take(2).rev() {
            let mut row = a.cut_bottom(25.0);
            ui.right(&format!("{d} 天"), row.cut_right(96.0), 14.0, 500, c.dim);
            ui.text(&other.title, row, 14.0, 400, c.dim);
        }
    }
    ui.center(&item.target_date, a.cut_bottom(32.0 * s), 16.0 * s, 450, c.dim);
    let text = match n {
        0 => "今天".into(),
        n if n < 0 => format!("已过 {} 天", -n),
        _ => format!("{n} 天"),
    };
    let font = 54.0 * s;
    ui.center(&text, a, font * a.w / ui.p.measure(&text, font, 600).max(a.w), 600, c.text);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_uses_local_calendar_days() {
        let now = Date::new(2028, 2, 28);
        assert_eq!(days(now, "2028-03-01"), Some(2));
        assert_eq!(days(now, "2028-02-28"), Some(0));
        assert_eq!(days(now, "2028-02-27"), Some(-1));
        for bad in ["2027-02-29", "2028-02-295", "2028-2-29", "0000-01-01"] {
            assert_eq!(days(now, bad), None);
        }
    }
    #[test]
    fn each_widget_has_three_increasing_sizes() {
        assert_eq!(Widget::ALL.len(), 7);
        for &kind in Widget::ALL {
            let mut prev = (0.0, 0.0);
            for &variant in WidgetSize::ALL {
                let next = size(kind, variant);
                assert!(next.0 > prev.0 && next.1 > prev.1);
                assert!(next.0 >= 216.0 && next.1 >= 144.0);
                prev = next;
            }
        }
    }
}
