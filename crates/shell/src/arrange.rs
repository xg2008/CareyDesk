//! Window placement uses physical monitor coordinates. WINDOWPLACEMENT itself is
//! in workspace coordinates, so keep it verbatim for restoration.
use crate::{
    app::{App, Tick},
    state::*,
    ui::*,
    views::topic,
};
use smooth_core::{config::LayoutCell as Cell, edit::TextBox, rect};
use smooth_platform::{
    apps,
    util::{self, hwnd},
    wins::{self, Win},
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Clone)]
pub enum Action {
    Toggle,
    Preset(usize),
    Remember,
    Template(usize),
    Split(bool, i32),
    Select(usize),
    Bind(usize, Cell),
    Launch(usize),
    Keyword,
    Save,
    Switch(String),
}
#[derive(Default)]
pub struct Session {
    monitor: isize,
    original: std::collections::HashMap<isize, Vec<Snapshot>>,
    waiting: std::collections::HashMap<isize, Waiting>,
    edit: Vec<Cell>,
    selected: usize,
    template: Option<usize>,
    split: [i32; 2],
}
impl Session {
    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.active_on(self.monitor)
    }
    pub fn active_on(&self, id: isize) -> bool {
        self.original.contains_key(&id)
    }
    fn begin(&mut self, shots: Vec<Snapshot>) {
        self.original.insert(self.monitor, shots);
    }
    // Keep only live windows which declined restoration. A second click retries
    // those windows without disturbing windows already restored and used again.
    fn restore_with(&mut self, mut put_back: impl FnMut(&Snapshot) -> bool) -> Option<usize> {
        let mut shots = self.take()?;
        shots.reverse();
        shots.retain(|s| !put_back(s));
        let remaining = shots.len();
        if remaining > 0 {
            shots.reverse();
            self.begin(shots);
        }
        Some(remaining)
    }
    fn take(&mut self) -> Option<Vec<Snapshot>> {
        self.waiting.remove(&self.monitor);
        self.original.remove(&self.monitor)
    }
}
struct Waiting {
    monitor: isize,
    preset: bool,
    cells: Vec<Cell>,
    used: HashSet<isize>,
    area: RECT,
    until: Instant,
}
struct Snapshot {
    win: Win,
    placement: WINDOWPLACEMENT,
    bounds: RECT,
}
fn capture(win: &Win) -> Option<Snapshot> {
    if win.pid == std::process::id() {
        return None;
    }
    let h = hwnd(win.hwnd);
    if wins::pid(h) != win.pid {
        return None;
    }
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut bounds = RECT::default();
    unsafe {
        GetWindowPlacement(h, &mut placement).ok()?;
        GetWindowRect(h, &mut bounds).ok()?;
    }
    Some(Snapshot { win: win.clone(), placement, bounds })
}
fn normalize(a: RECT, r: RECT) -> [f64; 4] {
    let (w, h) = ((a.right - a.left).max(1) as f64, (a.bottom - a.top).max(1) as f64);
    [(r.left - a.left) as f64 / w, (r.top - a.top) as f64 / h, (r.right - r.left) as f64 / w, (r.bottom - r.top) as f64 / h]
}
fn project(a: RECT, [x, y, w, h]: [f64; 4]) -> RECT {
    let col = |u: f64| a.left + ((a.right - a.left) as f64 * u.clamp(0., 1.)).round() as i32;
    let row = |v: f64| a.top + ((a.bottom - a.top) as f64 * v.clamp(0., 1.)).round() as i32;
    RECT { left: col(x), top: row(y), right: col(x + w), bottom: row(y + h) }
}
fn area(app: &App, monitor: isize) -> Option<RECT> {
    let screen = app.screen(monitor)?;
    let m = &screen.m;
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        GetMonitorInfoW(HMONITOR(monitor as _), &mut info).ok().ok()?;
    }
    let mut r = info.rcWork;
    let strip = if screen.has_dock(&app.st) { (crate::layout::STRIP * screen.scale).ceil() as i32 } else { 0 };
    if app.st.cfg.bar.edge == smooth_core::config::Edge::Bottom {
        r.bottom = r.bottom.min(m.y + m.h - strip)
    } else {
        r.top = r.top.max(m.y + strip)
    }
    if crate::views::topbar::enabled(&app.st, monitor) {
        r.top = r.top.max(m.y + (crate::views::topbar::HEIGHT * screen.scale).ceil() as i32)
    }
    Some(r)
}
fn template(kind: usize, [x, y]: [i32; 2]) -> Vec<Cell> {
    let (x, y) = (
        match (kind, x) {
            (2, 67) => 2. / 3.,
            (3, 33) => 1. / 3.,
            _ => x as f64 / 100.,
        },
        y as f64 / 100.,
    );
    let right = 1. - x;
    let cells = match kind {
        5 => vec![[0., 0., 0.25, 1.], [0.25, 0., 0.5, 1.], [0.75, 0., 0.25, 1.]],
        6 => vec![[0., 0., 0.5, 1.], [0.5, 0., 0.5, 1.]],
        7 => vec![[0., 0., 0.65, 1.], [0.65, 0., 0.35, 1.]],
        1 | 2 => vec![[0., 0., x, 1.], [x, 0., right, 1.]],
        3 => vec![[0., 0., x, 1.], [x, 0., right / 2., 1.], [x + right / 2., 0., right / 2., 1.]],
        4 => vec![[0., 0., x, y], [x, 0., right, y], [0., y, x, 1. - y], [x, y, right, 1. - y]],
        _ => vec![[0., 0., x, 1.], [x, 0., right, y], [x, y, right, 1. - y]],
    };
    cells.into_iter().map(|bounds| Cell { bounds, ..Default::default() }).collect()
}
fn presets(ratio: f32) -> &'static [(&'static str, usize)] {
    if ratio >= 2.8 {
        &[("32:9 三栏办公", 5), ("32:9 对半双屏", 6)]
    } else if ratio > 2. {
        &[("21:9 左右双栏", 6), ("21:9 主副分屏", 7)]
    } else {
        &[]
    }
}
fn defaults() -> Vec<Cell> {
    let mut cells = template(0, [50, 50]);
    for (c, name) in cells.iter_mut().zip(["T3 Code", "WPS", "Gemini"]) {
        c.title = name.into();
    }
    cells
}
fn display_slot(monitor: isize) -> String {
    match util::monitors().iter().position(|m| m.id == monitor) {
        Some(i) if i > 0 => format!("display-{} / ", i + 1),
        _ => String::new(),
    }
}
fn selected<'a>(b: &'a smooth_core::config::Bar, slot: &str) -> &'a str {
    if slot.is_empty() {
        &b.current_layout
    } else {
        b.screen_plans.get(slot).map_or("默认", String::as_str)
    }
}
fn select(b: &mut smooth_core::config::Bar, slot: String, name: String) {
    if slot.is_empty() {
        b.current_layout = name;
    } else {
        b.screen_plans.insert(slot, name);
    }
}
fn current(st: &State) -> Vec<Cell> {
    let b = &st.cfg.bar;
    let slot = display_slot(st.monitor);
    b.layouts.get(&format!("{slot}{}", selected(b, &slot))).filter(|v| !v.is_empty()).cloned().unwrap_or_else(defaults)
}
fn binding(st: &State, w: &Win) -> Cell {
    Cell { id: st.owner.get(&w.hwnd).cloned().unwrap_or_else(|| w.aumid.clone()), exe: w.exe.clone(), title: w.title.clone(), ..Default::default() }
}
fn remember(st: &State, shots: &[Snapshot], monitor: isize, area: RECT) -> Vec<Cell> {
    shots.iter().filter(|s| s.win.monitor == monitor && !s.win.minimized).map(|s| Cell { bounds: normalize(area, s.bounds), ..binding(st, &s.win) }).collect()
}
fn score(st: &State, c: &Cell, w: &Win) -> u8 {
    let id = st.owner.get(&w.hwnd).map_or(w.aumid.as_str(), String::as_str);
    let exact = !c.id.is_empty() && (c.id.eq_ignore_ascii_case(id) || c.id.eq_ignore_ascii_case(&w.aumid));
    let exe = !c.exe.is_empty() && c.exe.eq_ignore_ascii_case(&w.exe);
    let key = c.title.to_lowercase();
    let title = !key.is_empty() && w.title.to_lowercase().contains(&key);
    if exact || exe {
        return 4 + u8::from(exact) + 2 * u8::from(title);
    }
    if !c.id.is_empty() || !c.exe.is_empty() || key.is_empty() {
        return 0;
    }
    let exe = w.exe.to_lowercase();
    if !exe.is_empty() && (exe == key || exe.rsplit(['\\', '/']).next() == Some(key.as_str())) {
        return 3;
    }
    if util::file_stem(&w.exe).to_lowercase().contains(&key) || st.app_name(id).to_lowercase().contains(&key) {
        2
    } else if title {
        1
    } else {
        0
    }
}
fn place(st: &State, job: &mut Waiting) -> usize {
    let mut failed = 0;
    job.cells.retain(|cell| {
        let Some(w) = st
            .wins
            .iter()
            .filter(|w| w.monitor == job.monitor && w.pid != std::process::id() && !job.used.contains(&w.hwnd) && (!job.preset || !w.minimized))
            .filter_map(|w| {
                let rank = if job.preset { 1 } else { score(st, cell, w) };
                (rank > 0).then_some((rank, w))
            })
            .max_by_key(|(k, w)| (*k, w.hwnd == st.active && job.used.is_empty()))
            .map(|(_, w)| w)
        else {
            return true;
        };
        let h = hwnd(w.hwnd);
        let r = project(job.area, cell.bounds);
        if wins::pid(h) != w.pid || r.right <= r.left || r.bottom <= r.top || wins::hung(w.hwnd) {
            failed += 1;
            return false;
        }
        job.used.insert(w.hwnd);
        unsafe {
            if IsIconic(h).as_bool() || IsZoomed(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            if SetWindowPos(h, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_SHOWWINDOW).is_err() {
                failed += 1;
            }
        }
        false
    });
    failed
}
fn restore(s: &Snapshot) -> bool {
    let h = hwnd(s.win.hwnd);
    // A closed window, or a handle Windows has reused, no longer belongs to us.
    if wins::pid(h) != s.win.pid {
        return true;
    }
    !wins::hung(s.win.hwnd) && unsafe { SetWindowPlacement(h, &s.placement).is_ok() }
}
impl App {
    fn place_layout(&mut self, job: &mut Waiting) {
        let failed = place(&self.st, job);
        if failed > 0 {
            self.say(&format!("{failed} 个窗口未能移动"), "请检查窗口是否响应或受权限限制");
        }
    }
    pub fn layout_retry(&mut self) {
        for (monitor, mut job) in std::mem::take(&mut self.st.arrangement.waiting) {
            self.st.arrangement.monitor = monitor;
            self.windows();
            self.place_layout(&mut job);
            if job.used.is_empty() && Instant::now() >= job.until {
                self.st.arrangement.take();
                self.dirty |= topic::VIEW;
                self.say("未找到方案中的窗口", "请检查绑定的应用");
                continue;
            }
            if !job.cells.is_empty() && Instant::now() < job.until {
                self.st.arrangement.waiting.insert(monitor, job);
                self.after(Tick::Layout, 400);
            }
        }
    }
    pub fn layout_action(&mut self, action: Action, monitor: isize) {
        use Action::*;
        self.st.arrangement.monitor = monitor;
        self.st.monitor = monitor;
        self.dirty |= topic::VIEW;
        match action {
            Remember | Toggle | Preset(_) => {
                self.close(false);
                if matches!(action, Toggle) {
                    if let Some(remaining) = self.st.arrangement.restore_with(restore) {
                        if self.st.arrangement.waiting.is_empty() {
                            self.cancel(Tick::Layout);
                        }
                        if remaining > 0 {
                            self.say(&format!("{remaining} 个窗口未还原，再点重试"), "");
                        }
                        return;
                    }
                }
                self.windows();
                let Some(area) = area(self, monitor) else { return };
                let shots: Vec<_> = self.st.wins.iter().filter(|w| w.monitor == monitor).filter_map(capture).collect();
                if shots.len() != self.st.wins.iter().filter(|w| w.monitor == monitor && w.pid != std::process::id()).count() && !matches!(action, Remember) {
                    return self.say("窗口列表已变化，请重试", "未能完整保存原布局");
                }
                if matches!(action, Remember) {
                    let layout = remember(&self.st, &shots, monitor, area);
                    let n = layout.len();
                    if n == 0 {
                        return self.say("未找到可记住的窗口", "");
                    }
                    self.set(|c| {
                        let slot = display_slot(monitor);
                        let key = format!("{slot}{}", selected(&c.bar, &slot));
                        c.bar.layouts.insert(key, layout);
                    });
                    return self.say(&format!("已记住 {n} 个窗口布局"), "");
                }
                let preset = matches!(action, Preset(_));
                let cells = if let Preset(k) = action { template(k, [50, 50]) } else { current(&self.st) };
                let mut job = Waiting { monitor, preset, cells, used: HashSet::new(), area, until: Instant::now() + Duration::from_secs(15) };
                self.st.arrangement.waiting.remove(&monitor);
                if !self.st.arrangement.active_on(monitor) {
                    self.st.arrangement.begin(shots);
                }
                self.place_layout(&mut job);
                let mut started = HashSet::new();
                job.cells.retain(|c| {
                    let id = if c.id.is_empty() { &c.exe } else { &c.id };
                    if !c.launch || id.is_empty() {
                        return false;
                    }
                    if started.insert(id.clone()) {
                        let id = id.clone();
                        util::thread("layout-launch", move || {
                            apps::launch(&id, false);
                        });
                    }
                    true
                });
                if !job.cells.is_empty() {
                    self.st.arrangement.waiting.insert(monitor, job);
                    self.after(Tick::Layout, 400);
                } else if job.used.is_empty() {
                    self.st.arrangement.take();
                    self.open(What::LayoutEditor, Some(monitor), None);
                }
            }
            Save => {
                let name = self.st.draft(Field::LayoutName).trim().to_string();
                if name.is_empty() {
                    return self.say("请填写方案名称", "");
                }
                let cells = self.st.arrangement.edit.clone();
                self.set(|c| {
                    let slot = display_slot(monitor);
                    c.bar.layouts.insert(format!("{slot}{name}"), cells);
                    select(&mut c.bar, slot, name);
                });
                self.say("已保存并设为默认布局", "");
            }
            Switch(name) => {
                self.set(|c| select(&mut c.bar, display_slot(monitor), name));
                prepare(&mut self.st);
            }
            Select(i) => self.st.arrangement.selected = i,
            Keyword => {
                let title = self.st.draft(Field::Keyword).trim().to_string();
                let i = self.st.arrangement.selected;
                if !title.is_empty() {
                    self.layout_action(Bind(i, Cell { title, ..Default::default() }), monitor);
                }
            }
            Bind(i, cell) => {
                let a = &mut self.st.arrangement;
                if let Some(old) = a.edit.get_mut(i) {
                    *old = Cell { bounds: old.bounds, ..cell };
                    a.selected = i;
                }
            }
            Launch(i) => {
                if let Some(c) = self.st.arrangement.edit.get_mut(i) {
                    if !c.id.is_empty() || !c.exe.is_empty() {
                        c.launch ^= true
                    } else {
                        self.say("请先从应用列表绑定", "")
                    }
                }
            }
            Template(_) | Split(_, _) => {
                let a = &mut self.st.arrangement;
                match action {
                    Template(k) => {
                        a.template = Some(k);
                        a.split = [
                            match k {
                                2 => 67,
                                3 => 33,
                                _ => 50,
                            },
                            50,
                        ];
                    }
                    Split(horizontal, d) => {
                        let v = &mut a.split[usize::from(!horizontal)];
                        *v = (*v + d).clamp(20, 80);
                    }
                    _ => unreachable!(),
                }
                if let Some(k) = a.template {
                    let mut cells = template(k, a.split);
                    for (new, old) in cells.iter_mut().zip(&a.edit) {
                        *new = Cell { bounds: new.bounds, ..old.clone() };
                    }
                    a.edit = cells;
                    a.selected = 0;
                }
            }
        }
    }
}
pub fn prepare(st: &mut State) {
    let cells = current(st);
    let b = &st.cfg.bar;
    let slot = display_slot(st.monitor);
    let name = selected(b, &slot);
    st.drafts.insert(Field::LayoutName, TextBox::new(name));
    st.drafts.insert(Field::Keyword, TextBox::default());
    let a = &mut st.arrangement;
    a.template = (!b.layouts.contains_key(&format!("{slot}{name}"))).then_some(0);
    a.edit = cells;
    a.split = [50, 50];
    a.selected = 0;
}
pub fn menu(st: &State, m: &Menu) -> Vec<(char, String, Act)> {
    let mut rows = vec![];
    match m {
        Menu::Layout => {
            if let Some(m) = util::monitors().iter().find(|m| m.id == st.monitor) {
                for &(name, k) in presets(m.w as f32 / m.h as f32) {
                    rows.push((g::WINDOW, name.into(), Act::Arrange(Action::Preset(k))));
                }
            }
            rows.extend([(g::SCREEN, "记住当前屏幕布局".into(), Act::Arrange(Action::Remember)), (g::APPS, "布置模式".into(), Act::Toggle(What::LayoutEditor))]);
        }
        Menu::Plans => {
            let slot = display_slot(st.monitor);
            if !st.cfg.bar.layouts.contains_key(&format!("{slot}默认")) {
                rows.push((g::WINDOW, "默认".into(), Act::Arrange(Action::Switch("默认".into()))));
            }
            for key in st.cfg.bar.layouts.keys() {
                if slot.is_empty() && key.starts_with("display-") && key.contains(" / ") {
                    continue;
                }
                let Some(name) = key.strip_prefix(&slot) else { continue };
                rows.push((if name == selected(&st.cfg.bar, &slot) { g::CHECK } else { g::WINDOW }, name.into(), Act::Arrange(Action::Switch(name.into()))));
            }
        }
        Menu::Bind(i) => {
            let bind = |c| Act::Arrange(Action::Bind(*i, c));
            rows.push((g::CLOSE, "清除绑定".into(), bind(Cell::default())));
            for w in st.wins.iter().filter(|w| w.monitor == st.monitor && w.pid != std::process::id()) {
                rows.push((g::WINDOW, format!("窗口   {}", w.title), bind(binding(st, w))));
            }
            for a in st.apps.iter().filter(|a| crate::drawer::useful(a)) {
                rows.push((g::APPS, a.name.clone(), bind(Cell { id: a.id.clone(), exe: a.target.clone(), ..Default::default() })));
            }
        }
        _ => {}
    }
    rows
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (674f32.min(ctx.w - 16.), 412. + if presets(ctx.w / ctx.h).is_empty() { 0. } else { 44. } + st.arrangement.edit.len() as f32 * 42.)
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = &st.arrangement;
    let mut page = ui.p.area().inset(22., 18.);
    let mut header = page.cut_top(36.);
    ui.icon_button(header.cut_right(34.).center(32., 32.), g::CLOSE, "关闭", Act::Close);
    header.cut_right(6.);
    ui.button(header.cut_right(116.), Some(g::DOWN), "切换方案", Kind::Normal, Act::Open(What::Menu(Menu::Plans)));
    header.cut_right(10.);
    ui.field(header.cut_right((header.w * 0.65).min(280.)), Field::LayoutName, "输入新名称另存", None, 14.);
    ui.text("布置模式", header, 19., 650, c.text);
    page.cut_top(14.);
    let choices: Vec<_> =
        ["左一右二", "左右均分", "左宽右窄", "三列均分", "四宫格"].iter().enumerate().map(|(i, s)| (s.to_string(), a.template == Some(i), Act::Arrange(Action::Template(i)))).collect();
    let wide = presets(ui.ctx.w / ui.ctx.h);
    if !wide.is_empty() {
        let extras: Vec<_> = wide.iter().map(|&(name, k)| (name.to_string(), a.template == Some(k), Act::Arrange(Action::Template(k)))).collect();
        ui.segments(page.cut_top(38.), &extras);
        page.cut_top(6.);
    }
    ui.segments(page.cut_top(38.), &choices);
    page.cut_top(14.);
    let canvas = page.cut_top(174.);
    ui.p.fill(canvas, 12., c.well);
    let canvas = canvas.inset(7., 7.);
    let label = |cell: &Cell| {
        if !cell.id.is_empty() {
            st.app_name(&cell.id)
        } else if !cell.title.is_empty() {
            cell.title.clone()
        } else {
            "选择应用".into()
        }
    };
    for (i, cell) in a.edit.iter().enumerate() {
        let [x, y, w, h] = cell.bounds.map(|v| v as f32);
        let r = rect(
            canvas.x + canvas.w * x.clamp(0., 1.),
            canvas.y + canvas.h * y.clamp(0., 1.),
            canvas.w * ((x + w).clamp(0., 1.) - x.clamp(0., 1.)),
            canvas.h * ((y + h).clamp(0., 1.) - y.clamp(0., 1.)),
        );
        if r.w < 12. || r.h < 12. {
            continue;
        }
        let r = r.inset(3., 3.);
        let on = a.selected == i;
        ui.p.fill(r, 8., if on { c.accent.alpha(0.32) } else { c.raised });
        ui.p.stroke(r, 8., 1., if on { c.accent } else { c.line });
        let title = format!("{:02}    {}", i + 1, label(cell));
        if r.w > 38. && r.h > 20. {
            ui.center(&title, r.inset(8., 0.), 14., 600, c.text);
        }
        ui.spot(r, &title, 8., Act::Arrange(Action::Select(i)));
    }
    let ratios = page.cut_top(50.).inset(0., 9.);
    if a.template.is_some_and(|k| k < 5) {
        for (i, mut col) in ratios.columns(2, 18.).into_iter().enumerate() {
            if i == 1 && !matches!(a.template, Some(0 | 4)) {
                continue;
            }
            for (dir, amount) in [("+", 5), ("−", -5)] {
                ui.button(col.cut_right(36.).inset(2., 0.), None, dir, Kind::Normal, Act::Arrange(Action::Split(i == 0, amount)));
            }
            ui.text(&format!("{}   {}%", if i == 0 { "左侧宽度" } else { "上方高度" }, a.split[i]), col, 13., 500, c.dim);
        }
    } else {
        ui.text("已保存的窗口比例，选择上方模板可重新分割", ratios, 13., 400, c.dim);
    }
    for (i, cell) in a.edit.iter().enumerate() {
        let mut row = page.cut_top(42.).inset(0., 4.);
        ui.button(row.cut_left(42.), None, &format!("{:02}", i + 1), if i == a.selected { Kind::Primary } else { Kind::Normal }, Act::Arrange(Action::Select(i)));
        ui.button(row.cut_right(128.), None, if cell.launch { "✓ 未打开时启动" } else { "未打开时启动" }, if cell.launch { Kind::Primary } else { Kind::Normal }, Act::Arrange(Action::Launch(i)));
        ui.button(row.inset(8., 0.), None, &format!("{}   ▾", label(cell)), Kind::Normal, Act::Open(What::Menu(Menu::Bind(i))));
    }
    page.cut_top(12.);
    let mut foot = page.cut_top(36.);
    ui.button(foot.cut_right(132.), None, "保存为默认方案", Kind::Primary, Act::Arrange(Action::Save));
    foot.cut_right(10.);
    ui.button(foot.cut_right(92.), None, "绑定所选格", Kind::Normal, Act::Arrange(Action::Keyword));
    foot.cut_right(8.);
    ui.field(foot, Field::Keyword, "进程名或标题关键词", Some(g::SEARCH), 13.);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> RECT {
        RECT { left: -1920, top: 32, right: 0, bottom: 1010 }
    }
    #[test]
    fn wide_screen_templates_tile_work_area() {
        for (w, h, expected) in [(5120, 1440, vec![5, 6]), (3440, 1440, vec![6, 7]), (2560, 1600, vec![])] {
            assert_eq!(presets(w as f32 / h as f32).iter().map(|p| p.1).collect::<Vec<_>>(), expected);
            for k in expected {
                let a = RECT { left: -w, top: 40, right: 0, bottom: h - 80 };
                let cells = template(k, [50, 50]);
                let rects = cells.iter().map(|c| project(a, c.bounds)).collect::<Vec<_>>();
                assert_eq!(rects[0].left, -w);
                assert_eq!(rects.last().unwrap().right, 0);
                assert!(rects.windows(2).all(|r| r[0].right == r[1].left));
                assert_eq!(
                    cells[0].bounds[2],
                    match k {
                        5 => 0.25,
                        6 => 0.5,
                        _ => 0.65,
                    }
                );
            }
        }
    }
    #[test]
    fn percentages_and_shared_edges() {
        let a = screen();
        let cells = defaults();
        assert_eq!(cells[0].bounds, [0., 0., 0.5, 1.]);
        assert_eq!(cells[1].bounds, [0.5, 0., 0.5, 0.5]);
        assert_eq!(cells[2].bounds, [0.5, 0.5, 0.5, 0.5]);
        for (k, x) in [50, 50, 67, 33, 50].into_iter().enumerate() {
            let v = template(k, [x, 50]);
            let rs: Vec<_> = v.iter().map(|c| project(a, c.bounds)).collect();
            assert_eq!(rs[0].right, rs[1].left);
            let area: i32 = rs.iter().map(|r| (r.right - r.left) * (r.bottom - r.top)).sum();
            assert_eq!(area, 1920 * 978);
            for r in rs {
                assert_eq!(project(a, normalize(a, r)), r);
            }
        }
    }
    #[test]
    fn remember_and_restore() {
        let st = crate::render::demo(true, None, None);
        let a = screen();
        let mut shots: Vec<_> = st
            .wins
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, w)| Snapshot { win: w.clone(), bounds: project(a, defaults()[i].bounds), placement: WINDOWPLACEMENT { showCmd: [1, 2, 3][i], ..Default::default() } })
            .collect();
        shots[0].win.minimized = false;
        shots[1].win.minimized = true;
        shots[2].win.monitor = 2;
        let cells = remember(&st, &shots, 1, a);
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].bounds, defaults()[0].bounds);
        assert_eq!(cells[0].id, st.owner[&shots[0].win.hwnd]);
        let mut session = Session::default();
        assert!(!session.active());
        session.begin(shots);
        assert!(session.active());
        let mut order = vec![];
        assert_eq!(
            session.restore_with(|s| {
                order.push(s.placement.showCmd);
                false
            }),
            Some(3)
        );
        assert_eq!(order, [3, 2, 1]);
        let restored = session.take().unwrap();
        assert_eq!(restored.iter().map(|s| s.placement.showCmd).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(!session.active() && session.take().is_none());
        session.begin(restored);
        assert_eq!(session.restore_with(|s| s.placement.showCmd != 2), Some(1));
        assert_eq!(session.restore_with(|s| s.placement.showCmd == 2), Some(0));
        assert!(!session.active());
    }
    #[test]
    fn process_path_title_and_id_match() {
        let st = crate::render::demo(true, None, None);
        let mut win = st.wins[0].clone();
        win.exe = r"X:\tools\T3 Code.exe".into();
        win.title = "CareyDesk 正在编辑".into();
        let matches = |name: &str| score(&st, &Cell { title: name.into(), ..Default::default() }, &win);
        assert!(matches("t3 code.exe") > 0 && matches("CareyDesk") > 0 && matches(&win.exe) > 0);
        assert_eq!(matches("Other"), 0);
        assert!(score(&st, &binding(&st, &win), &win) > matches("CareyDesk"));
    }
    #[test]
    fn selection_and_undo_are_local_to_the_display() {
        let mut b = smooth_core::config::Bar::default();
        select(&mut b, String::new(), "office".into());
        select(&mut b, "display-2 / ".into(), "cinema".into());
        assert_eq!(selected(&b, ""), "office");
        assert_eq!(selected(&b, "display-2 / "), "cinema");
        let mut s = Session::default();
        s.monitor = 1;
        s.begin(vec![]);
        s.monitor = 2;
        s.begin(vec![]);
        assert_eq!(s.restore_with(|_| true), Some(0));
        assert!(s.active_on(1) && !s.active_on(2));
    }
    #[test]
    fn saved_layout_keeps_bindings() {
        let mut cfg = smooth_core::config::Config::default();
        cfg.bar.layouts.insert("工作".into(), defaults());
        cfg.bar.current_layout = "工作".into();
        let parsed = smooth_core::config::Config::parse(&serde_json::to_string(&cfg).unwrap());
        assert_eq!(parsed.bar.layouts[&parsed.bar.current_layout], defaults());
    }
}
