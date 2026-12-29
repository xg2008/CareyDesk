//! Clock panel with tools, clipboard history, to-dos, notifications and calendar.
use super::bar::music_color;
use crate::state::*;
use crate::tactile3d::{self, Content, Sculpture::*, Tile};
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::date::{clock, countdown, minutes};
use smooth_core::i18n::{long_date, month, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 488.0;
const PAD: f32 = 18.0;
const TOOLS: f32 = 24.0 + 58.0 * 3.0 + 16.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes), (h.calendar, Tab::Calendar)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn agenda_height(st: &State) -> f32 {
    let n = st.agenda(st.day).len();
    if n == 0 {
        40.0
    } else {
        n as f32 * 40.0
    }
}

fn calendar_height(st: &State) -> f32 {
    34.0 + 22.0 + weeks(st) as f32 * 40.0 + 8.0 + agenda_height(st) + 8.0 + 40.0
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let mut y = 2.0 * PAD + 42.0 + TOOLS + 14.0 + 50.0;
    if st.timer_view.is_some() {
        y += 60.0;
    }
    if let Some(t) = tab(st) {
        let n = rows(st, t);
        y += 46.0
            + match t {
                Tab::Calendar => calendar_height(st),
                Tab::Todo => (n as f32 * row_height(t)).max(110.0) + 42.0,
                _ if n == 0 => 156.0,
                _ => n as f32 * row_height(t) + 34.0,
            };
    }
    (W.min(ctx.w - 16.0), y)
}

fn shortcuts() -> [(char, &'static str, Act); 9] {
    use crate::dock::Console;
    [
        (g::SPEED, "任务管理", Act::TaskManager),
        (g::DOWN, "视频下载", Act::Arroxy),
        (g::CALC, "计算器", Act::Url("calc.exe".into())),
        (g::CLOCK, "计时", Act::TimerView(false)),
        (g::TIMER, "倒计时", Act::TimerView(true)),
        (g::CODE, "PowerShell", Act::Console(Console::PowerShell)),
        (g::WINDOW, "终端", Act::Console(Console::Terminal)),
        (g::SCREEN, "System 设置", Act::Url("ms-settings:".into())),
        (g::SETTINGS, "CareyDesk 设置", Act::Open(What::Settings(Page::General))),
    ]
}

fn toolbox(ui: &mut Ui, mut r: Rect) {
    let c = ui.c;
    ui.text("实用工具箱", r.cut_top(24.0).inset(3.0, 0.0), 12.5, 600, c.dim);
    let mut tools = shortcuts().into_iter().zip([
        FacetedOctahedronGold,
        LiquidMercuryBlobs,
        CubeMatrix3x3,
        NewtonsCradle,
        NewtonsCradle,
        InfinityTrackBeads,
        StackedGlassDiscs,
        OrbitRingPearl,
        LavenderTrefoilKnot,
    ]);
    for _ in 0..3 {
        for cell in r.cut_top(58.0).columns(3, 8.0) {
            let ((_, name, act), kind) = tools.next().unwrap();
            let on = matches!(act, Act::TimerView(v) if ui.st.timer_view == Some(v));
            ui.out.sprites.push(Sprite { key: name.into(), r: cell.inset(-2., -2.), draw: Drawn::Tactile(Tile(ui.st.material(), Content::Shortcut(kind, name, on))), magnify: false });
            ui.spot(cell, name, 16.0, act).pic = Some(name.into());
        }
        r.cut_top(8.0);
    }
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    let footer = a.cut_bottom(36.);
    a.cut_bottom(14.);
    let mut head = a.cut_top(34.0);
    let title = super::bar::greeting(st);
    let s = ui.spot(head, &title, 9.0, Act::Url("ms-settings:signinoptions".into()));
    s.tip = Some("打开账户登录选项".into());
    s.pic = Some("greeting".into());
    let date = format!("{}  {}", long_date(st.today()), st.clock(minutes(st.now)));
    ui.right(&date, head.cut_right(head.w * 0.54).inset(5.0, 0.0), 12.0, 500, ui.c.dim);
    ui.out.sprites.push(Sprite { key: "greeting".into(), r: head.inset(4., 0.), draw: Drawn::Tactile(Tile(st.material(), Content::Greeting(title))), magnify: false });
    a.cut_top(8.0);
    toolbox(ui, a.cut_top(TOOLS));
    crate::energy::footer(ui, footer);
    a.cut_top(14.0);
    if st.timer_view.is_some() {
        timer(ui, a.cut_top(52.0));
        a.cut_top(8.0);
    }
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => ("剪贴板", 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                    Tab::Calendar => ("日历", 0),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        ui.segments(a.cut_top(36.0), &items);
        a.cut_top(10.0);
        if on == Tab::Calendar {
            calendar(ui, a);
            return;
        }
        let mut list = a;
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        let rows = rows(st, on);
        if rows == 0 {
            match on {
                Tab::Calendar => unreachable!(),
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            }
        } else {
            draw_list(ui, on, list);
        }
    }
}

pub(super) fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    use smooth_platform::media::Cmd;
    transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    if st.timer_view == Some(true) {
        ui.button(a.cut_right(84.0), None, "开始", Kind::Primary, Act::StartCountdown);
        a.cut_right(8.0);
        ui.field(a, Field::Timer, "输入分钟数（1 至 1440）", Some(g::TIMER), 13.0);
    } else {
        let secs = st.elapsed + st.stopwatch.map(|t| t.elapsed()).unwrap_or_default();
        ui.text(&countdown(secs.as_secs() as i64), a.cut_left(112.0), 18.0, 600, c.text);
        ui.button(a.cut_right(100.0), Some(g::FOCUS), &format!("专注 {}", st.cfg.home.focus_minutes), Kind::Normal, Act::Focus);
        a.cut_right(8.0);
        ui.button(a.cut_right(66.0), None, "重置", Kind::Quiet, Act::ResetWatch);
        ui.button(a.cut_right(70.0), None, if st.stopwatch.is_some() { "暂停" } else { "开始" }, Kind::Primary, Act::Stopwatch);
    }
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
        Tab::Calendar => 0,
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 54.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
        Tab::Calendar => 0.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => {
            if smooth_core::i18n::chinese() {
                format!("{} 分钟前", s / 60)
            } else {
                format!("{} min", s / 60)
            }
        }
        3600..=86399 => {
            if smooth_core::i18n::chinese() {
                format!("{} 小时前", s / 3600)
            } else {
                format!("{} h", s / 3600)
            }
        }
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["dzień", "dni", "dni"]),
    }
}

fn draw_list(ui: &mut Ui, t: Tab, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let h = row_height(t);
    match t {
        Tab::Calendar => calendar(ui, a),
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                tactile3d::draw_tactile_pill(ui.p, r.inset(2., 3.), st.material());
                r = r.inset(6., 0.);
                let hit = rect(r.x, r.y + 1.0, r.w - 60.0, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. } | StashKind::Image(_)) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                let tile = r.cut_left(62.0).center(62.0, 44.0);
                if let Some(b) = i.face().and_then(|p| st.icon(&format!("preview:{p}"))) {
                    ui.p.image_fit(&b, tile, 1.0);
                } else {
                    super::clips::tile(ui, i, tile.center(34.0, 34.0), 8.0);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                let pin = r.cut_right(30.0).center(28.0, 28.0);
                if i.pinned {
                    ui.p.fill(pin, 8.0, c.accent.alpha(0.3));
                }
                ui.icon_button(pin, if i.pinned { g::UNPIN } else { g::PIN }, if i.pinned { "取消置顶" } else { "置顶" }, Act::StashPin(i.id));
                r.cut_right(9.0);
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            let clear = a.center(174.0, 28.0);
            ui.button(clear, None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                tactile3d::draw_tactile_pill(ui.p, r.inset(2., 3.), st.material());
                r = r.inset(6., 0.);
                let hit = rect(r.x, r.y + 1.0, r.w - 60.0, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                tactile3d::draw_tactile_pill(ui.p, r.inset(2., 3.), st.material());
                r = r.inset(6., 0.);
                let hit = rect(r.x, r.y + 1.0, r.w - 60.0, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0, 600, c.text);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
            ui.button(a.center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = if smooth_core::i18n::chinese() { format!("{}年 {}", st.day.y, month(st.day.m)) } else { format!("{} {}", month(st.day.m), st.day.y) };
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(g::DOWN, t.cut_right(20.0), 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (start, end, title, place, own) in &list {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        ui.text(&when, r.cut_left(62.0), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}
