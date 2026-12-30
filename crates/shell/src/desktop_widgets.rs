//! Owned, non-activating composition targets. Like the overlay windows, their
//! WndProc only queues input. All configuration and drawing run on the UI thread.
use crate::{
    acts::At,
    app::{App, Tick},
    fences,
    overlay::{Overlay, Slot},
    state::*,
    ui::{Ctx, Spot, Ui},
    views::{desktop_widgets as view, topic},
    win::{self, Button, Ev},
};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::{
    config::{DesktopWidgetKind as Widget, DesktopWidgetPlacement, WidgetSize},
    rect, Rect,
};
use smooth_platform::{
    desktop_host::*,
    util::{self, hwnd, id},
};
use std::{collections::HashMap, rc::Rc};
use windows::{
    core::*,
    Win32::{
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::Desktop::DesktopWindowTarget,
};

struct Window(isize);
impl Drop for Window {
    fn drop(&mut self) {
        win::destroy(self.0);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Content {
    Widget(Widget, WidgetSize),
    Fence(usize),
}

struct Tile {
    content: Content,
    scale: f32,
    ctx: Ctx,
    bounds: Rect,
    spots: Vec<Spot>,
    layer: Layer,
    glass: Glass,
    target: DesktopWindowTarget,
    window: Window,
}

impl Drop for Tile {
    fn drop(&mut self) {
        if matches!(self.content, Content::Fence(_)) {
            crate::drop::refuse(self.window.0);
        }
        // Disconnect composition on the UI thread while the target HWND still exists.
        let _ = self.target.Close();
    }
}

impl Tile {
    fn new(gfx: &Rc<Gfx>, ctx: Ctx, k: f32, item: &DesktopWidgetPlacement, bounds: Rect) -> Result<Self> {
        Self::create(gfx, ctx, k, Content::Widget(item.kind, item.size), bounds)
    }
    fn create(gfx: &Rc<Gfx>, ctx: Ctx, k: f32, content: Content, bounds: Rect) -> Result<Self> {
        let h = unsafe {
            CreateWindowExW(DESKTOP_EX_STYLE, win::CLASS, None, WS_POPUP, bounds.x as i32, bounds.y as i32, bounds.w as i32, bounds.h as i32, None, None, Some(GetModuleHandleW(None)?.into()), None)?
        };
        let window = Window(id(h));
        configure_desktop_window(h);
        unsafe {
            let on = 1i32;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, (&on as *const i32).cast(), 4);
        }
        let radius = 22.0 * k;
        win::region(window.0, &[(0, 0, bounds.w as i32, bounds.h as i32, radius as i32)]);
        let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)? };
        let glass = Glass::new(gfx, (bounds.w, bounds.h))?;
        target.SetRoot(&glass.root)?;
        glass.move_to(Shape { rect: rect(0.0, 0.0, bounds.w, bounds.h), radius }, None)?;
        let layer = gfx.layer()?;
        glass.content.Children()?.InsertAtTop(&layer.visual)?;
        glass.show()?;
        if matches!(content, Content::Fence(_)) {
            crate::drop::accept(window.0);
        }
        Ok(Self { content, scale: k, ctx, bounds, spots: vec![], layer, glass, target, window })
    }
    fn style(&self, gfx: &Rc<Gfx>, st: &State, screen: &Overlay, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        // Wallpaper brushes on the full overlay have monitor-sized coordinates.
        // A small window needs just the region underneath it.
        let style = &screen.style;
        if let (Backdrop::Wallpaper(_), Some(b)) = (&style.backdrop, wall) {
            let layer = gfx.layer()?;
            let m = &screen.m;
            let r = self.bounds;
            layer.paint(r.w, r.h, 1.0, |p| p.image(b, rect(m.x as f32 - r.x, m.y as f32 - r.y, m.w as f32, m.h as f32), 0.0, 1.0))?;
            let local = GlassStyle::new(gfx, Backdrop::Wallpaper(layer.brush().cast()?), self.scale, 0.0)?;
            self.glass.style(&local, &st.pal)
        } else {
            self.glass.style(style, &st.pal)
        }
    }
    fn paint(&mut self, st: &State) -> Result<()> {
        let (w, h) = match self.content {
            Content::Widget(k, size) => view::size(k, size),
            Content::Fence(_) => (self.bounds.w / self.scale, self.bounds.h / self.scale),
        };
        self.layer.paint(w, h, self.scale, |p| {
            let mut ui = Ui::new(p, st, self.ctx);
            match self.content {
                Content::Widget(k, size) => view::draw(&mut ui, k, size),
                Content::Fence(i) => fences::draw(&mut ui, i),
            }
            self.spots = ui.out.spots;
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.spots.iter().position(|s| s.r.contains(x as f32 / self.scale, y as f32 / self.scale))
    }
    fn place(&mut self, r: Rect) -> Result<()> {
        let resized = (r.w, r.h) != (self.bounds.w, self.bounds.h);
        if resized {
            let radius = 22.0 * self.scale;
            self.glass.resize_overlay(r.w, r.h)?;
            self.glass.move_to(Shape { rect: rect(0.0, 0.0, r.w, r.h), radius }, None)?;
            win::region(self.window.0, &[(0, 0, r.w as i32, r.h as i32, radius as i32)]);
        }
        unsafe {
            SetWindowPos(hwnd(self.window.0), None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)?;
        }
        self.bounds = r;
        Ok(())
    }
}

struct Press {
    window: isize,
    grab: (i32, i32),
    spot: Option<usize>,
    moved: bool,
    initial: Rect,
    edges: (i8, i8),
}

#[derive(Default)]
pub struct DesktopWidgets {
    hidden: std::collections::HashSet<isize>,
    blank_click: Option<(isize, i32, i32, std::time::Instant)>,
    tiles: Vec<Tile>,
    hover: Option<(isize, usize)>,
    press: Option<Press>,
    restyle: bool,
    click: Option<(isize, i32, i32, std::time::Instant)>,
}

// MSAA distinguishes the list background from an icon without reading Explorer memory.
fn blank_desktop(x: i32, y: i32) -> bool {
    use smooth_platform::wins::class;
    use windows::Win32::{Foundation::POINT, UI::Accessibility::*};
    unsafe {
        let point = POINT { x, y };
        let w = WindowFromPoint(point);
        if !matches!(class(GetAncestor(w, GA_ROOT)).as_str(), "Progman" | "WorkerW") {
            return false;
        }
        match class(w).as_str() {
            "Progman" | "WorkerW" | "SHELLDLL_DefView" => true,
            "SysListView32" => {
                let mut acc = None;
                let mut child = Default::default();
                if AccessibleObjectFromPoint(point, &mut acc, &mut child).is_err() {
                    return false;
                }
                acc.and_then(|a| a.get_accRole(&child).ok()).and_then(|v| i32::try_from(&v).ok()).is_some_and(|role| matches!(role as u32, ROLE_SYSTEM_LIST | ROLE_SYSTEM_CLIENT))
            }
            _ => false,
        }
    }
}
#[test]
fn double_click_only_changes_one_screen() {
    let mut w = DesktopWidgets::default();
    w.toggle_screen(2);
    assert!(w.hidden.contains(&2) && !w.hidden.contains(&1));
    w.toggle_screen(1);
    w.toggle_screen(2);
    assert_eq!(w.hidden.into_iter().collect::<Vec<_>>(), [1]);
}
fn work(s: &Overlay) -> Rect {
    let m = &s.m;
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(HMONITOR(m.id as _), &mut info) }.as_bool() {
        let r = info.rcWork;
        rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
    } else {
        rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)
    }
}

// Config coordinates live in the virtual desktop, including negative origins.
// Snap in physical pixels using the destination display's DIP scale.
fn snapped(item: &DesktopWidgetPlacement, area: Rect, k: f32) -> Rect {
    let (w, h) = view::size(item.kind, item.size);
    let (w, h) = ((w * k).ceil(), (h * k).ceil());
    let (x, y) = snap_widget_rect(item.x, item.y, w, h, area, 12.0 * k);
    rect(x.round(), y.round(), w, h)
}

fn automatic(item: &DesktopWidgetPlacement, area: Rect, k: f32, used: &[Rect]) -> Rect {
    free_area(snapped(item, area, k), area, k, used)
}

fn free_area(mut r: Rect, area: Rect, k: f32, used: &[Rect]) -> Rect {
    let gap = 12.0 * k;
    let mut y = area.y + gap * 4.0;
    while y + r.h <= area.bottom() {
        let mut x = area.x + gap * 2.0;
        while x + r.w <= area.right() {
            r.x = x.round();
            r.y = y.round();
            if !used.iter().any(|q| r.x < q.right() + gap - 1.0 && r.right() + gap - 1.0 > q.x && r.y < q.bottom() + gap - 1.0 && r.bottom() + gap - 1.0 > q.y) {
                return r;
            }
            x += gap;
        }
        y += gap;
    }
    r
}

fn zone_rect(z: &smooth_core::config::DesktopFenceZone, area: Rect, k: f32) -> Rect {
    let w = (z.width.max(fences::MIN_W) * k).ceil().min(area.w);
    let h = (if z.collapsed { fences::HEADER } else { z.height.max(fences::MIN_H) } * k).ceil().min(area.h);
    // A saved physical position has already been snapped at drag end.
    let grid = if z.placed { 0.0 } else { 12.0 * k };
    let (x, y) = snap_widget_rect(z.x, z.y, w, h, area, grid);
    rect(x.round(), y.round(), w, h)
}

fn resize(initial: Rect, edges: (i8, i8), delta: (f32, f32), k: f32) -> Rect {
    let axis = |start: f32, len: f32, d: f32, edge: i8, min: f32| {
        let size = (len + d * edge as f32).max(min * k).round();
        (if edge < 0 { start + len - size } else { start }, size)
    };
    let (x, w) = axis(initial.x, initial.w, delta.0, edges.0, fences::MIN_W);
    let (y, h) = axis(initial.y, initial.h, delta.1, edges.1, fences::MIN_H);
    rect(x, y, w, h)
}

impl DesktopWidgets {
    pub fn desktop_click(&mut self) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
        let (x, y) = util::cursor();
        let prev = self.blank_click.take();
        if !blank_desktop(x, y) {
            return false;
        }
        let monitor = util::monitor_at(x, y);
        if let Some((id, px, py, time)) = prev {
            if id == monitor
                && unsafe {
                    time.elapsed().as_millis() <= GetDoubleClickTime() as u128 && (x - px).abs() * 2 <= GetSystemMetrics(SM_CXDOUBLECLK) && (y - py).abs() * 2 <= GetSystemMetrics(SM_CYDOUBLECLK)
                }
            {
                self.toggle_screen(id);
                return true;
            }
        }
        self.blank_click = Some((monitor, x, y, std::time::Instant::now()));
        false
    }
    fn toggle_screen(&mut self, id: isize) {
        if !self.hidden.remove(&id) {
            self.hidden.insert(id);
        }
        self.tiles.retain(|t| !matches!(t.content, Content::Fence(_)) || t.ctx.monitor != id);
    }
    pub fn reveal_all(&mut self) {
        self.hidden.clear();
        self.blank_click = None;
    }
    pub fn remember_locked(&self, zones: &mut [smooth_core::config::DesktopFenceZone]) {
        for t in &self.tiles {
            let Content::Fence(i) = t.content else { continue };
            if let Some(z) = zones.get_mut(i).filter(|z| z.locked && !z.placed) {
                (z.x, z.y, z.placed) = (t.bounds.x, t.bounds.y, true);
            }
        }
    }
    pub fn fence(&self, h: isize) -> Option<usize> {
        self.tiles.iter().find_map(|t| match t.content {
            Content::Fence(i) if t.window.0 == h => Some(i),
            _ => None,
        })
    }
    pub fn convert_trigger(&self, h: isize, (x, y): (i32, i32), screens: &[Overlay]) -> Option<(isize, f32, f32)> {
        let t = self.tiles.iter().find(|t| t.window.0 == h && matches!(t.content, Content::Fence(_)))?;
        let s = screens.iter().find(|s| s.m.id == t.ctx.monitor)?;
        if !fences::trigger(t.bounds.w / t.scale).contains(x as f32 / t.scale, y as f32 / t.scale) {
            return None;
        }
        let (x, y) = s.point(t.bounds.x as i32 + x - s.m.x, t.bounds.y as i32 + y - s.m.y);
        Some((t.ctx.monitor, x, y))
    }
    pub fn has(&self, kind: Widget) -> bool {
        self.tiles.iter().any(|t| matches!(t.content,Content::Widget(k,_) if k==kind))
    }
    pub fn restyle(&mut self) {
        self.restyle = true;
    }
    pub fn repair(&self) {
        for t in &self.tiles {
            survive_show_desktop(hwnd(t.window.0));
        }
    }
    pub fn refresh(&mut self, gfx: &Rc<Gfx>, st: &State, screens: &[Overlay], walls: &HashMap<isize, Rc<Bitmap>>, dirty: u32) -> Result<()> {
        let items = &st.cfg.widgets.items;
        let zones = if st.cfg.fences.enabled { st.cfg.fences.zones.as_slice() } else { &[] };
        self.tiles.retain(|t| {
            !screens.is_empty()
                && match t.content {
                    Content::Widget(k, size) => items.iter().any(|i| i.enabled && i.kind == k && i.size == size),
                    Content::Fence(i) => i < zones.len(),
                }
        });
        if screens.is_empty() {
            return Ok(());
        }
        if dirty != topic::ALL && !self.restyle {
            for t in &mut self.tiles {
                let topics = match t.content {
                    Content::Widget(k, _) => view::topics(k),
                    Content::Fence(_) => topic::LISTS,
                };
                if dirty & topics != 0 {
                    t.paint(st)?;
                }
            }
            return Ok(());
        }
        let mut used = vec![];
        let area = work(&screens[0]);
        let screen_at = |x, y| screens.iter().find(|s| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32).contains(x, y)).unwrap_or(&screens[0]);
        let mut plan = vec![];
        // Reserve manual placements first. Auto zones share the widgets' free-space grid.
        for auto in [false, true] {
            for item in items.iter().filter(|w| w.enabled && (!w.placed && (w.x, w.y) == (0.0, 0.0)) == auto) {
                let screen = if auto { &screens[0] } else { screen_at(item.x, item.y) };
                let r = if auto { automatic(item, area, screen.scale, &used) } else { snapped(item, work(screen), screen.scale) };
                used.push(r);
                plan.push((Content::Widget(item.kind, item.size), screen, r));
            }
            for (i, z) in zones.iter().enumerate().filter(|(_, z)| ((z.x, z.y) == (0.0, 0.0) && !z.placed) == auto) {
                let screen = if auto { &screens[0] } else { screen_at(z.x, z.y) };
                if self.hidden.contains(&screen.m.id) {
                    continue;
                }
                let mut r = zone_rect(z, work(screen), screen.scale);
                if auto {
                    r = free_area(r, area, screen.scale, &used);
                }
                used.push(r);
                plan.push((Content::Fence(i), screen, r));
            }
        }
        for (content, screen, r) in plan {
            self.tiles.retain(|t| t.content != content || (t.scale == screen.scale && t.ctx.monitor == screen.m.id));
            if let Some(t) = self.tiles.iter_mut().find(|t| t.content == content) {
                let moving = self.press.as_ref().is_some_and(|p| p.window == t.window.0);
                let changed = !moving && t.bounds != r;
                if changed {
                    t.place(r)?;
                }
                if changed || self.restyle || t.layer.stale() {
                    t.style(gfx, st, screen, walls.get(&screen.m.id))?;
                }
                t.paint(st)?;
            } else {
                let mut t = match content {
                    Content::Widget(kind, _) => Tile::new(gfx, screen.ctx, screen.scale, items.iter().find(|w| w.kind == kind).unwrap(), r)?,
                    Content::Fence(_) => Tile::create(gfx, screen.ctx, screen.scale, content, r)?,
                };
                t.style(gfx, st, screen, walls.get(&screen.m.id))?;
                t.paint(st)?;
                win::visible(t.window.0, true);
                survive_show_desktop(hwnd(t.window.0));
                self.tiles.push(t);
            }
        }
        self.restyle = false;
        Ok(())
    }
}

impl App {
    fn zone_input(&mut self, i: usize, e: &Ev, h: isize, x: i32, y: i32) -> bool {
        use std::time::Instant;
        let Some(z) = self.st.cfg.fences.zones.get(i) else { return true };
        let t = self.widgets.tiles.iter_mut().find(|t| t.window.0 == h).unwrap();
        let Some(screen) = self.screens.iter().find(|s| s.m.id == t.ctx.monitor) else { return true };
        let (px, py) = screen.point(t.bounds.x as i32 + x - screen.m.x, t.bounds.y as i32 + y - screen.m.y);
        let at = At { monitor: t.ctx.monitor, slot: Slot::Sheet, from: rect(px, py, 0.0, 0.0), x: px, y: py };
        let k = t.scale;
        match e {
            Ev::Release(_, Button::Right, ..) => {
                let menu = match t.hit(x, y).map(|j| &t.spots[j].act) {
                    Some(Act::Url(path)) if std::path::Path::new(path).is_dir() => Menu::Transfer(i, path.clone()),
                    _ => Menu::Fence(i),
                };
                self.open_menu(What::Menu(menu), at.monitor, px, py);
            }
            Ev::Press(_, Button::Left, ..) => {
                let edge = |v: i32, len: f32| {
                    if v as f32 <= 7.0 * k {
                        -1
                    } else if v as f32 >= len - 7.0 * k {
                        1
                    } else {
                        0
                    }
                };
                let edges = if z.locked || z.collapsed {
                    (0, 0)
                } else if t.bounds.w - x as f32 <= 24.0 * k && t.bounds.h - y as f32 <= 24.0 * k {
                    (1, 1)
                } else {
                    (edge(x, t.bounds.w), edge(y, t.bounds.h))
                };
                let spot = if edges == (0, 0) { t.hit(x, y) } else { None };
                if spot.is_none() && edges == (0, 0) && y as f32 > fences::HEADER * k {
                    return true;
                }
                self.widgets.press = Some(Press { window: h, grab: (x, y), spot, moved: false, initial: t.bounds, edges });
                win::capture(Some(h));
            }
            Ev::Move(..) if !z.locked => {
                let Some(p) = self.widgets.press.as_mut().filter(|p| p.window == h && p.spot.is_none()) else { return true };
                let (cx, cy) = util::cursor();
                let delta = (cx as f32 - p.initial.x - p.grab.0 as f32, cy as f32 - p.initial.y - p.grab.1 as f32);
                if !p.moved && delta.0.abs().max(delta.1.abs()) < 4.0 * k {
                    return true;
                }
                p.moved = true;
                if p.edges == (0, 0) {
                    let _ = t.place(p.initial.offset(delta.0, delta.1));
                } else {
                    let mut r = resize(p.initial, p.edges, delta, k);
                    let area = work(screen);
                    r.w = r.w.min(area.w);
                    r.h = r.h.min(area.h);
                    if r != t.bounds && t.place(r).is_ok() {
                        let _ = t.paint(&self.st);
                    }
                }
            }
            Ev::Release(_, Button::Left, ..) => {
                let Some(p) = self.widgets.press.take().filter(|p| p.window == h) else { return true };
                win::capture(None);
                if p.moved {
                    self.widgets.click = None;
                    let (cx, cy) = util::cursor();
                    let dst = self.screens.iter().find(|s| s.m.id == util::monitor_at(cx, cy)).unwrap_or(screen);
                    let mut updated = z.clone();
                    updated.placed = false;
                    if p.edges == (0, 0) {
                        updated.x = cx as f32 - p.grab.0 as f32 * dst.scale / k;
                        updated.y = cy as f32 - p.grab.1 as f32 * dst.scale / k;
                    } else {
                        updated.x = t.bounds.x;
                        updated.y = t.bounds.y;
                        updated.width = t.bounds.w / k;
                        updated.height = t.bounds.h / k;
                    }
                    let r = zone_rect(&updated, work(dst), dst.scale);
                    (updated.x, updated.y, updated.placed) = (r.x, r.y, true);
                    self.widgets.restyle();
                    self.dirty = topic::ALL;
                    self.set(|c| c.fences.zones[i] = updated);
                } else if let Some(j) = p.spot.filter(|&j| Some(j) == t.hit(x, y)) {
                    self.widgets.click = None;
                    let action = t.spots[j].act.clone();
                    self.act(action, at);
                } else if p.spot.is_none() && p.edges == (0, 0) {
                    let delay = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
                    if self.widgets.click.take().is_some_and(|(win, a, b, when)| win == h && (x - a).abs().max((y - b).abs()) <= (5.0 * k) as i32 && when.elapsed().as_millis() <= delay as u128) {
                        let r = t.bounds;
                        self.set(|c| {
                            let z = &mut c.fences.zones[i];
                            z.collapsed ^= true;
                            z.placed = true;
                            z.x = r.x;
                            z.y = r.y;
                        });
                    } else {
                        self.widgets.click = Some((h, x, y, Instant::now()));
                    }
                }
            }
            _ => {}
        }
        true
    }
    pub fn show_fence_tip(&mut self) {
        let Some((win, index)) = self.widgets.hover else { return };
        let Some(tile) = self.widgets.tiles.iter().find(|t| t.window.0 == win) else { return };
        let Some(screen) = self.screens.iter().find(|s| s.m.id == tile.ctx.monitor) else { return };
        let (x, y) = util::cursor();
        if tile.hit(x - tile.bounds.x as i32, y - tile.bounds.y as i32) != Some(index) || self.shown.menu.is_some() || self.shown.panel.is_some() {
            return;
        }
        let spot = &tile.spots[index];
        let Some(text) = spot.tip.clone() else { return };
        let (dx, dy) = screen.point(tile.bounds.x as i32 - screen.m.x, tile.bounds.y as i32 - screen.m.y);
        self.shown.tip = Some(crate::overlay::Panel { what: What::FenceTip(text), monitor: tile.ctx.monitor, from: spot.r.offset(dx, dy), top: false });
        self.dirty |= topic::VIEW;
    }

    fn track_fence_tip(&mut self, e: &Ev) {
        let hover = match *e {
            Ev::Move(h, x, y) if self.widgets.press.is_none() => {
                self.widgets.tiles.iter().find(|t| t.window.0 == h && matches!(t.content, Content::Fence(_))).and_then(|t| t.hit(x, y).filter(|&j| t.spots[j].tip.is_some()).map(|j| (h, j)))
            }
            Ev::Leave(h) if self.widgets.hover.is_some_and(|(win, _)| win == h) => None,
            Ev::Press(..) | Ev::Lost => None,
            _ => return,
        };
        if self.widgets.hover == hover {
            return;
        }
        self.widgets.hover = hover;
        self.cancel(Tick::FenceTip);
        if self.shown.tip.as_ref().is_some_and(|p| matches!(p.what, What::FenceTip(_))) {
            self.shown.tip = None;
            self.dirty |= topic::VIEW;
        }
        if hover.is_some() {
            self.after(Tick::FenceTip, 400);
        }
    }

    pub fn widget_input(&mut self, e: &Ev) -> bool {
        self.track_fence_tip(e);
        let (h, x, y) = match *e {
            Ev::Press(h, _, x, y) | Ev::Release(h, _, x, y) | Ev::Move(h, x, y) => (h, x, y),
            Ev::Lost if self.widgets.press.is_some() && !win::captured() => {
                for tile in &self.widgets.tiles {
                    let _ = tile.glass.press(false, self.motion.bounce());
                }
                self.widgets.press = None;
                self.dirty = topic::ALL;
                return true;
            }
            _ => return false,
        };
        // Non-activating widgets don't generate focus loss for an open menu.
        if self.shown.menu.is_some() && matches!(e, Ev::Press(_, Button::Left, ..)) && self.widgets.tiles.iter().any(|t| t.window.0 == h) {
            self.dismiss_menu();
            return true;
        }
        let Some(t) = self.widgets.tiles.iter_mut().find(|t| t.window.0 == h) else {
            return false;
        };
        let (kind, size) = match t.content {
            Content::Fence(i) => return self.zone_input(i, e, h, x, y),
            Content::Widget(k, size) => (k, size),
        };
        let Some(screen) = self.screens.iter().find(|s| s.m.id == t.ctx.monitor) else {
            return true;
        };
        let (px, py) = screen.point(t.bounds.x as i32 + x - screen.m.x, t.bounds.y as i32 + y - screen.m.y);
        let at = At { monitor: t.ctx.monitor, slot: Slot::Sheet, from: rect(px, py, 0.0, 0.0), x: px, y: py };
        match *e {
            Ev::Release(_, Button::Right, ..) if self.widgets.press.is_none() => self.open_menu(What::Menu(Menu::DesktopWidget(kind)), at.monitor, px, py),
            Ev::Press(_, Button::Left, ..) => {
                self.widgets.press = Some(Press { window: h, grab: (x, y), spot: t.hit(x, y), moved: false, initial: t.bounds, edges: (0, 0) });
                let _ = t.glass.press(true, self.motion.feedback());
                win::capture(Some(h));
            }
            Ev::Move(..) => {
                let Some(p) = self.widgets.press.as_mut().filter(|p| p.window == h && p.spot.is_none()) else {
                    return true;
                };
                if self.st.cfg.widgets.locked {
                    return true;
                }
                if !p.moved && (x - p.grab.0).abs().max((y - p.grab.1).abs()) < (4.0 * t.scale) as i32 {
                    return true;
                }
                p.moved = true;
                let (cx, cy) = util::cursor();
                let _ = t.place(rect((cx - p.grab.0) as f32, (cy - p.grab.1) as f32, t.bounds.w, t.bounds.h));
            }
            Ev::Release(_, Button::Left, ..) => {
                let Some(p) = self.widgets.press.take().filter(|p| p.window == h) else {
                    return true;
                };
                let _ = t.glass.press(false, self.motion.bounce());
                win::capture(None);
                if p.moved {
                    let (x, y) = util::cursor();
                    let dst = self.screens.iter().find(|s| s.m.id == util::monitor_at(x, y)).unwrap_or(screen);
                    let ratio = dst.scale / t.scale;
                    let proposed = DesktopWidgetPlacement { kind, size, x: x as f32 - p.grab.0 as f32 * ratio, y: y as f32 - p.grab.1 as f32 * ratio, ..Default::default() };
                    let r = snapped(&proposed, work(dst), dst.scale);
                    self.widgets.restyle();
                    self.dirty = topic::ALL;
                    self.set(|c| {
                        if let Some(w) = c.widgets.items.iter_mut().find(|w| w.kind == kind) {
                            w.placed = true;
                            w.x = r.x;
                            w.y = r.y;
                        }
                    });
                } else if let Some(i) = p.spot.filter(|&i| Some(i) == t.hit(x, y)) {
                    let act = t.spots[i].act.clone();
                    self.act(act, at);
                } else if p.spot.is_none() && kind == Widget::Music && t.hit(x, y).is_none() {
                    self.open(What::Player { fullscreen: false }, Some(at.monitor), None);
                }
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_targets_paint_all_sizes_and_glass_presets_without_activation() -> Result<()> {
        use smooth_core::{color::Palette, config::GlassPreset};
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        win::register()?;
        let gfx = Gfx::new()?;
        let mut st = crate::render::demo(true, None, None);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1280.0, h: 720.0 };
        let style = GlassStyle::new(&gfx, Backdrop::Live, 1.25, 1.0)?;
        for &kind in Widget::ALL {
            for &size in WidgetSize::ALL {
                let item = DesktopWidgetPlacement { kind, size, ..Default::default() };
                let r = snapped(&item, rect(0.0, 0.0, 1600.0, 900.0), 1.25);
                let mut tile = Tile::new(&gfx, ctx, 1.25, &item, r)?;
                st.cfg.widgets.clock_analog = size != WidgetSize::Small;
                for &preset in GlassPreset::ALL {
                    st.pal = Palette::with_preset(true, st.accent, st.cfg.look.tint, preset);
                    tile.glass.style(&style, &st.pal)?;
                    tile.paint(&st)?;
                }
                assert!(!unsafe { IsWindowVisible(hwnd(tile.window.0)) }.as_bool());
                let (w, h) = view::size(kind, size);
                assert!(tile.spots.iter().all(|s| s.r.x >= 0.0 && s.r.y >= 0.0 && s.r.right() <= w && s.r.bottom() <= h));
                if matches!(kind, Widget::Music | Widget::Todo) {
                    assert_eq!(tile.spots.len(), 3);
                }
                let h = hwnd(tile.window.0);
                let target = tile.target.clone();
                drop(tile);
                assert!(!unsafe { IsWindow(Some(h)) }.as_bool());
                assert!(target.Root().is_err());
            }
        }
        st.cfg.fences.zones.push(fences::new_zone("测试分区"));
        let mut zone = Tile::create(&gfx, ctx, 1.25, Content::Fence(0), rect(0.0, 0.0, 400.0, 300.0))?;
        for &preset in GlassPreset::ALL {
            st.pal = Palette::with_preset(true, st.accent, st.cfg.look.tint, preset);
            zone.glass.style(&style, &st.pal)?;
            for collapsed in [false, true] {
                st.cfg.fences.zones[0].collapsed = collapsed;
                let r = zone_rect(&st.cfg.fences.zones[0], rect(0.0, 0.0, 1600.0, 900.0), 1.25);
                zone.place(r)?;
                zone.paint(&st)?;
                assert!(zone.spots.iter().all(|s| s.r.right() <= r.w / 1.25 && s.r.bottom() <= r.h / 1.25));
                assert!(!unsafe { IsWindowVisible(hwnd(zone.window.0)) }.as_bool());
            }
        }
        Ok(())
    }

    #[test]
    fn dropped_tiles_stay_in_the_destination_work_area() {
        for (area, scale) in [(rect(-1920.0, -120.0, 1920.0, 1032.0), 1.25), (rect(0.0, 48.0, 2560.0, 1392.0), 1.75)] {
            for &kind in Widget::ALL {
                for (x, y) in [(-9000.0, -9000.0), (9000.0, 9000.0), (f32::NAN, f32::INFINITY)] {
                    let item = DesktopWidgetPlacement { kind, size: WidgetSize::Large, x, y, ..Default::default() };
                    let r = snapped(&item, area, scale);
                    assert!(r.x >= area.x && r.y >= area.y && r.right() <= area.right() && r.bottom() <= area.bottom());
                }
            }
        }
    }

    #[test]
    fn zone_layout_and_rollup_survive_config_reload() {
        let mut cfg = smooth_core::config::Config::default();
        assert!(!cfg.fences.enabled);
        fences::toggle(&mut cfg);
        assert_eq!(cfg.fences.zones.len(), 2);
        let area = rect(-1600.0, 0.0, 1600.0, 900.0);
        let z = &mut cfg.fences.zones[1];
        z.x = -1325.0;
        z.y = 128.0;
        z.placed = true;
        let legacy: smooth_core::config::DesktopFenceZone = serde_json::from_str(r#"{"title":"legacy"}"#).unwrap();
        assert!(legacy.display_names.is_empty());
        z.entries.push("文档.pdf".into());
        z.display_names.insert("文档.pdf".into(), "项目文档".into());
        let normal = zone_rect(z, area, 1.25);
        assert_eq!((normal.x, normal.y), (-1325.0, 128.0));
        let drag = smooth_core::config::DesktopFenceZone { placed: false, ..z.clone() };
        assert_eq!(zone_rect(&drag, area, 1.25).x, -1330.0);
        assert_eq!(resize(normal, (-1, 1), (25.0, 20.0), 1.25).right(), normal.right());
        z.collapsed = true;
        z.locked = true;
        assert_eq!(zone_rect(z, area, 1.25).h, 55.0);
        let path = std::env::temp_dir().join(format!("careydesk-fence-{}.toml", std::process::id()));
        cfg.save(&path).unwrap();
        let mut loaded = smooth_core::config::Config::load(&path);
        let _ = std::fs::remove_file(path);
        assert_eq!(loaded.fences, cfg.fences);
        loaded.fences.zones[1].collapsed = false;
        assert_eq!(zone_rect(&loaded.fences.zones[1], area, 1.25), normal);
    }
    #[test]
    fn placed_fences_preserve_physical_edges_and_only_clamp_outside_work_area() {
        let area = rect(0., 0., 3840., 2160.);
        let mut z = fences::new_zone("edge");
        z.placed = true;
        z.width = 480.;
        for x in [0., 40., 2840., 2880.] {
            z.x = x;
            assert_eq!(zone_rect(&z, area, 2.).x, x);
        }
        z.x = 3000.;
        z.y = -100.;
        let r = zone_rect(&z, area, 2.);
        assert_eq!((r.right(), r.y), (3840., 0.));
    }
    #[test]
    fn auto_layout_fits_all_seven_at_fractional_dpi() {
        let mut used = vec![];
        let area = rect(-1600.0, 0.0, 1600.0, 900.0);
        for &kind in Widget::ALL {
            let item = DesktopWidgetPlacement { kind, ..Default::default() };
            let r = automatic(&item, area, 1.25, &used);
            assert!(r.x >= area.x && r.right() <= 0.0 && r.bottom() <= area.bottom());
            assert!(used.iter().all(|q| r.right() <= q.x || q.right() <= r.x || r.bottom() <= q.y || q.bottom() <= r.y));
            used.push(r);
        }
        for title in ["常用工作区", "快捷收纳"] {
            let z = fences::new_zone(title);
            let r = free_area(zone_rect(&z, area, 1.25), area, 1.25, &used);
            assert!(r.x >= area.x && r.right() <= area.right() && r.bottom() <= area.bottom());
            assert!(used.iter().all(|q| r.right() <= q.x || q.right() <= r.x || r.bottom() <= q.y || q.bottom() <= r.y));
            used.push(r);
        }
    }
}
