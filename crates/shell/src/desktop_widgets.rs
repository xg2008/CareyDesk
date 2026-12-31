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
    radius_dip: f32,
    chrome_hidden: bool,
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
        crate::uia::forget(self.window.0);
        // Disconnect composition on the UI thread while the target HWND still exists.
        let _ = self.target.Close();
    }
}

impl Tile {
    fn new(gfx: &Rc<Gfx>, ctx: Ctx, k: f32, item: &DesktopWidgetPlacement, bounds: Rect) -> Result<Self> {
        Self::create(gfx, ctx, k, Content::Widget(item.kind, item.size), bounds, 22.0)
    }
    fn create(gfx: &Rc<Gfx>, ctx: Ctx, k: f32, content: Content, bounds: Rect, radius_dip: f32) -> Result<Self> {
        let h = unsafe {
            CreateWindowExW(DESKTOP_EX_STYLE, win::CLASS, None, WS_POPUP, bounds.x as i32, bounds.y as i32, bounds.w as i32, bounds.h as i32, None, None, Some(GetModuleHandleW(None)?.into()), None)?
        };
        let window = Window(id(h));
        configure_desktop_window(h);
        unsafe {
            let on = 1i32;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, (&on as *const i32).cast(), 4);
        }
        let radius = radius_dip * k;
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
        Ok(Self { content, scale: k, ctx, bounds, radius_dip, chrome_hidden: false, spots: vec![], layer, glass, target, window })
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
    fn set_chrome_hidden(&mut self, hidden: bool) -> Result<()> {
        if self.chrome_hidden != hidden {
            self.glass.set_chrome_visible(!hidden)?;
            self.chrome_hidden = hidden;
        }
        Ok(())
    }
    fn paint(&mut self, st: &State) -> Result<()> {
        self.paint_with(st, None, 0.0, None)
    }
    fn paint_with(&mut self, st: &State, genie: Option<fences::GenieFrame>, marquee_offset: f32, hovered_spot: Option<usize>) -> Result<()> {
        let (w, h) = match self.content {
            Content::Widget(k, size) => view::size(k, size),
            Content::Fence(_) => (self.bounds.w / self.scale, self.bounds.h / self.scale),
        };
        let draw_surface_glass = genie.is_some();
        self.layer.paint(w, h, self.scale, |p| {
            let mut ui = Ui::new(p, st, self.ctx);
            match self.content {
                Content::Widget(k, size) => view::draw(&mut ui, k, size),
                Content::Fence(i) => fences::draw_with_hover(&mut ui, i, genie, marquee_offset, draw_surface_glass, hovered_spot),
            }
            self.spots = ui.out.spots;
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.spots.iter().position(|s| s.r.contains(x as f32 / self.scale, y as f32 / self.scale))
    }
    fn place(&mut self, r: Rect) -> Result<()> {
        self.place_radius(r, self.radius_dip)
    }
    fn place_radius(&mut self, r: Rect, radius_dip: f32) -> Result<()> {
        let resized = (r.w, r.h) != (self.bounds.w, self.bounds.h) || (radius_dip - self.radius_dip).abs() > 0.1;
        self.radius_dip = radius_dip;
        if resized {
            let radius = radius_dip * self.scale;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FenceAnimKind {
    Genie(fences::StowDirection),
    Flight(Option<fences::StowDirection>),
}

#[derive(Clone, Copy, Debug)]
struct FenceAnim {
    kind: FenceAnimKind,
    started: std::time::Instant,
    delay_ms: u64,
    duration_ms: u64,
    expanded_h: f32,
    stowed_h: f32,
    from_bounds: Rect,
    to_bounds: Rect,
    anim_bounds: Rect,
    final_bounds: Rect,
}

impl FenceAnim {
    fn progress(&self, now: std::time::Instant, reduced: bool) -> f32 {
        if reduced {
            return 1.0;
        }
        let elapsed_ms = now.saturating_duration_since(self.started).as_millis() as u64;
        if elapsed_ms <= self.delay_ms {
            0.0
        } else {
            ((elapsed_ms - self.delay_ms) as f32 / self.duration_ms.max(1) as f32).clamp(0.0, 1.0)
        }
    }
    fn sample(&self, now: std::time::Instant, reduced: bool) -> Option<fences::GenieFrame> {
        let dir = match self.kind {
            FenceAnimKind::Genie(d) | FenceAnimKind::Flight(Some(d)) => d,
            FenceAnimKind::Flight(None) => return None,
        };
        let t = self.progress(now, reduced);
        Some(fences::sample_genie(dir, t, self.expanded_h, self.stowed_h, reduced))
    }
    fn settled(&self, now: std::time::Instant, reduced: bool) -> bool {
        self.progress(now, reduced) >= 1.0
    }
    fn flight_rect(&self, now: std::time::Instant, reduced: bool) -> Rect {
        let t = self.progress(now, reduced);
        fences::lerp_rect(self.from_bounds, self.to_bounds, t)
    }
}

#[derive(Clone, Copy, Debug)]
struct FenceMarquee {
    elapsed_s: f32,
    last_step: std::time::Instant,
    offset: f32,
    overflow: f32,
}

impl Default for FenceMarquee {
    fn default() -> Self {
        Self { elapsed_s: 0.0, last_step: std::time::Instant::now(), offset: 0.0, overflow: 0.0 }
    }
}

pub fn fence_right_click_menu(zone_idx: usize, collapsed: bool, hit_act: Option<&Act>) -> Menu {
    if collapsed {
        return Menu::Fence(zone_idx);
    }
    match hit_act {
        Some(Act::Url(path)) if std::path::Path::new(path).is_dir() => Menu::Transfer(zone_idx, path.clone()),
        Some(Act::Url(path)) => Menu::File(path.clone()),
        _ => Menu::Fence(zone_idx),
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
    hovered_fence_bar: Option<usize>,
    fence_anims: HashMap<usize, FenceAnim>,
    fence_marquees: HashMap<usize, FenceMarquee>,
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

fn stack_work_area(s: &Overlay, st: &State) -> Rect {
    let area = work(s);
    let mut top = area.y;
    let mut bottom = area.bottom();
    if s.shows_top(st) {
        let top_bar_bottom = s.m.y as f32 + (crate::views::topbar::HEIGHT * s.scale).ceil();
        top = top.max(top_bar_bottom);
    }
    if s.has_dock(st) {
        let dock_px = (crate::layout::STRIP * s.scale).ceil();
        match st.cfg.bar.edge {
            smooth_core::config::Edge::Bottom => {
                let dock_top = (s.m.y + s.m.h) as f32 - dock_px;
                bottom = bottom.min(dock_top);
            }
            smooth_core::config::Edge::Top => {
                let top_offset = if s.shows_top(st) { crate::views::topbar::HEIGHT } else { 0.0 };
                let dock_bottom = s.m.y as f32 + ((crate::layout::STRIP + top_offset) * s.scale).ceil();
                top = top.max(dock_bottom);
            }
        }
    }
    rect(area.x, top, area.w, (bottom - top).max(fences::STOW_HEIGHT * s.scale))
}

fn zone_rect(z: &smooth_core::config::DesktopFenceZone, area: Rect, k: f32) -> Rect {
    let w = (z.width.max(fences::MIN_W) * k).ceil().min(area.w);
    let min_h = if z.stack_home.is_some() { fences::STOW_HEIGHT } else { fences::MIN_H };
    let h = (if z.collapsed { fences::STOW_HEIGHT } else { z.height.max(min_h) } * k).ceil().min(area.h);
    // A saved physical position has already been snapped at drag end.
    let grid = if z.placed { 0.0 } else { 12.0 * k };
    let (x, y) = snap_widget_rect(z.x, z.y, w, h, area, grid);
    rect(x.round(), y.round(), w, h)
}

fn zone_radius(z: &smooth_core::config::DesktopFenceZone) -> f32 {
    if z.collapsed {
        fences::STOW_HEIGHT * 0.5
    } else {
        22.0
    }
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
    pub fn has_overflowing_stowed_bar(&self, sh: &smooth_compose::painter::Shared, st: &State) -> bool {
        self.tiles.iter().any(|tile| {
            let Content::Fence(i) = tile.content else { return false };
            if self.hovered_fence_bar == Some(i) || self.fence_anims.contains_key(&i) {
                return false;
            }
            let Some(zone) = st.cfg.fences.zones.get(i).filter(|z| z.collapsed) else { return false };
            let bar_w = tile.bounds.w / tile.scale;
            let bar_h = tile.bounds.h / tile.scale;
            let viewport = fences::stowed_title_rect(bar_w, bar_h).w;
            let text_w = sh.measure(&zone.title, 13.5, 600, None).0;
            text_w > viewport + 1.0
        })
    }
    pub fn uia_fences(&self, st: &State) -> Vec<(isize, String, Rect, f32, Vec<Spot>)> {
        self.tiles
            .iter()
            .filter_map(|t| {
                let Content::Fence(i) = t.content else { return None };
                let title = st.cfg.fences.zones.get(i)?.title.clone();
                Some((t.window.0, title, t.bounds, t.scale, t.spots.clone()))
            })
            .collect()
    }
    pub fn uia_action(&self, h: isize, spot_idx: usize) -> Option<(Act, At)> {
        let t = self.tiles.iter().find(|t| t.window.0 == h)?;
        let spot = t.spots.get(spot_idx)?;
        let at = At { monitor: t.ctx.monitor, slot: Slot::Sheet, from: spot.r, x: spot.r.cx(), y: spot.r.cy() };
        Some((spot.act.clone(), at))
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
            let radius_dip = match content {
                Content::Fence(i) => zones.get(i).map_or(22.0, zone_radius),
                Content::Widget(..) => 22.0,
            };
            if let Some(t) = self.tiles.iter_mut().find(|t| t.content == content) {
                let moving = self.press.as_ref().is_some_and(|p| p.window == t.window.0);
                let animating = matches!(content, Content::Fence(i) if self.fence_anims.contains_key(&i));
                if animating {
                    if let Content::Fence(i) = content {
                        let anim = self.fence_anims[&i];
                        let now = std::time::Instant::now();
                        match anim.kind {
                            FenceAnimKind::Genie(_) => {
                                if let Some(frame) = anim.sample(now, false) {
                                    t.place_radius(anim.anim_bounds, 22.0)?;
                                    t.set_chrome_hidden(true)?;
                                    t.paint_with(st, Some(frame), 0.0, None)?;
                                }
                            }
                            FenceAnimKind::Flight(None) => {
                                let cur = anim.flight_rect(now, false);
                                t.set_chrome_hidden(false)?;
                                t.place_radius(cur, radius_dip)?;
                                let offset = self.fence_marquees.get(&i).map_or(0.0, |m| m.offset);
                                t.paint_with(st, None, offset, None)?;
                            }
                            FenceAnimKind::Flight(Some(_)) => {
                                let cur = anim.flight_rect(now, false);
                                if let Some(frame) = anim.sample(now, false) {
                                    let win_h = (anim.expanded_h * t.scale).ceil().max(cur.h);
                                    t.place_radius(rect(cur.x.round(), cur.y.round(), cur.w.round(), win_h), 22.0)?;
                                    t.set_chrome_hidden(true)?;
                                    t.paint_with(st, Some(frame), 0.0, None)?;
                                }
                            }
                        }
                    }
                    continue;
                }
                t.set_chrome_hidden(false)?;
                let changed = !moving && (t.bounds != r || (t.radius_dip - radius_dip).abs() > 0.1);
                if changed {
                    t.place_radius(r, radius_dip)?;
                }
                if changed || self.restyle || t.layer.stale() {
                    t.style(gfx, st, screen, walls.get(&screen.m.id))?;
                }
                let offset = match content {
                    Content::Fence(i) => self.fence_marquees.get(&i).map_or(0.0, |m| m.offset),
                    Content::Widget(..) => 0.0,
                };
                let hovered = self.hover.filter(|(win, _)| *win == t.window.0).map(|(_, idx)| idx);
                t.paint_with(st, None, offset, hovered)?;
            } else {
                let mut t = match content {
                    Content::Widget(kind, _) => Tile::new(gfx, screen.ctx, screen.scale, items.iter().find(|w| w.kind == kind).unwrap(), r)?,
                    Content::Fence(_) => Tile::create(gfx, screen.ctx, screen.scale, content, r, radius_dip)?,
                };
                t.style(gfx, st, screen, walls.get(&screen.m.id))?;
                let offset = match content {
                    Content::Fence(i) => self.fence_marquees.get(&i).map_or(0.0, |m| m.offset),
                    Content::Widget(..) => 0.0,
                };
                t.paint_with(st, None, offset, None)?;
                win::visible(t.window.0, true);
                survive_show_desktop(hwnd(t.window.0));
                self.tiles.push(t);
            }
        }
        self.fence_anims.retain(|i, _| *i < zones.len());
        self.fence_marquees.retain(|i, _| zones.get(*i).is_some_and(|z| z.collapsed));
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
                let hit_act = t.hit(x, y).map(|j| &t.spots[j].act);
                let menu = fence_right_click_menu(i, z.collapsed, hit_act);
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
                let zone_id = z.id.clone();
                let zone_collapsed = z.collapsed;
                let zone_clone = z.clone();
                let src_mon_key = fences::monitor_stack_key(&screen.m);
                let src_work = stack_work_area(screen, &self.st);
                let src_scale = screen.scale;
                let in_active_stack = self.st.cfg.fences.monitor_stacks.get(&src_mon_key).is_some_and(|s| s.active && s.order.iter().any(|id| id == &zone_id));

                if p.moved {
                    self.widgets.click = None;
                    let (cx, cy) = util::cursor();
                    let dst = self.screens.iter().find(|s| s.m.id == util::monitor_at(cx, cy)).unwrap_or(screen);
                    let dst_work = work(dst);
                    let dst_scale = dst.scale;
                    let mut updated = zone_clone;
                    updated.placed = false;
                    if p.edges == (0, 0) {
                        updated.x = cx as f32 - p.grab.0 as f32 * dst_scale / k;
                        updated.y = cy as f32 - p.grab.1 as f32 * dst_scale / k;
                    } else {
                        updated.x = t.bounds.x;
                        updated.y = t.bounds.y;
                        updated.width = t.bounds.w / k;
                        updated.height = t.bounds.h / k;
                    }
                    let r = zone_rect(&updated, dst_work, dst_scale);

                    if in_active_stack && p.edges == (0, 0) {
                        let dist_dip = (r.x - p.initial.x).hypot(r.y - p.initial.y) / k;
                        if dist_dip >= fences::STACK_DETACH_THRESHOLD_DIP {
                            let pre_bounds = self.capture_fence_bounds();
                            let old_zones = self.st.cfg.fences.zones.clone();
                            let mut next_cfg = self.st.cfg.fences.clone();
                            let slots = fences::detach_zone_from_stack(&mut next_cfg, &src_mon_key, i, r.x, r.y, src_work, src_scale).unwrap_or_default();
                            if !self.motion.reduced && !slots.is_empty() {
                                self.schedule_stack_flight(&pre_bounds, &slots, &old_zones, &next_cfg.zones, src_scale, 0);
                            }
                            self.widgets.restyle();
                            self.dirty = topic::ALL;
                            self.set(move |c| c.fences = next_cfg);
                            if !self.widgets.fence_anims.is_empty() {
                                self.after(Tick::FenceAnim, 0);
                            }
                        } else {
                            // Dragged below detach threshold: snap smoothly back into stack slot.
                            let cur = t.bounds;
                            if !self.motion.reduced && cur != p.initial {
                                let now = Instant::now();
                                self.widgets.fence_anims.insert(
                                    i,
                                    FenceAnim {
                                        kind: FenceAnimKind::Flight(None),
                                        started: now,
                                        delay_ms: 0,
                                        duration_ms: 200,
                                        expanded_h: (p.initial.h / k).max(fences::STOW_HEIGHT),
                                        stowed_h: fences::STOW_HEIGHT,
                                        from_bounds: cur,
                                        to_bounds: p.initial,
                                        anim_bounds: p.initial,
                                        final_bounds: p.initial,
                                    },
                                );
                                self.after(Tick::FenceAnim, 0);
                            } else {
                                let _ = t.place(p.initial);
                            }
                        }
                    } else {
                        (updated.x, updated.y, updated.placed) = (r.x, r.y, true);
                        self.widgets.restyle();
                        self.dirty = topic::ALL;
                        self.set(|c| c.fences.zones[i] = updated);
                    }
                } else if let Some(j) = p.spot.filter(|&j| Some(j) == t.hit(x, y)) {
                    self.widgets.click = None;
                    let action = t.spots[j].act.clone();
                    self.act(action, at);
                } else if p.spot.is_none() && p.edges == (0, 0) {
                    if zone_collapsed && in_active_stack {
                        // Single-click anywhere on a docked stack bar opens it in accordion mode.
                        self.widgets.click = None;
                        self.toggle_fence_stow(i);
                    } else {
                        let delay = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
                        if self.widgets.click.take().is_some_and(|(win, a, b, when)| win == h && (x - a).abs().max((y - b).abs()) <= (5.0 * k) as i32 && when.elapsed().as_millis() <= delay as u128) {
                            self.toggle_fence_stow(i);
                        } else {
                            self.widgets.click = Some((h, x, y, Instant::now()));
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }
    fn capture_fence_bounds(&self) -> HashMap<usize, (Rect, f32, isize)> {
        let mut map = HashMap::new();
        for t in &self.widgets.tiles {
            if let Content::Fence(i) = t.content {
                map.insert(i, (t.bounds, t.scale, t.ctx.monitor));
            }
        }
        map
    }

    fn screen_index_for_zone(&self, i: usize) -> Option<usize> {
        if self.screens.is_empty() {
            return None;
        }
        if let Some(mon_id) = self.widgets.tiles.iter().find_map(|t| (t.content == Content::Fence(i)).then_some(t.ctx.monitor)) {
            if let Some(idx) = self.screens.iter().position(|s| s.m.id == mon_id) {
                return Some(idx);
            }
        }
        let z = self.st.cfg.fences.zones.get(i)?;
        let (x, y) = if let Some([hx, hy, _, _]) = z.stack_home { (hx as f32, hy as f32) } else { (z.x, z.y) };
        self.screens
            .iter()
            .position(|s| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32).contains(x, y))
            .or(Some(0))
    }

    fn schedule_stack_flight(
        &mut self,
        pre_bounds: &HashMap<usize, (Rect, f32, isize)>,
        slots: &[fences::StackSlotLayout],
        old_zones: &[smooth_core::config::DesktopFenceZone],
        new_zones: &[smooth_core::config::DesktopFenceZone],
        scale: f32,
        stagger_ms: u64,
    ) {
        let now = std::time::Instant::now();
        let scale = scale.max(0.5);
        for (rank, slot) in slots.iter().enumerate() {
            let Some(&(from, _, _)) = pre_bounds.get(&slot.index) else { continue };
            let to = slot.rect;
            let was_collapsed = old_zones.get(slot.index).is_some_and(|z| z.collapsed);
            let now_collapsed = new_zones.get(slot.index).is_some_and(|z| z.collapsed);
            let morph = match (was_collapsed, now_collapsed) {
                (false, true) => Some(fences::StowDirection::Stow),
                (true, false) => Some(fences::StowDirection::Expand),
                _ => None,
            };
            if morph.is_none() && from == to {
                continue;
            }
            let expanded_h = match morph {
                Some(fences::StowDirection::Stow) => (from.h / scale).max(fences::MIN_H),
                Some(fences::StowDirection::Expand) => (to.h / scale).max(fences::STOW_HEIGHT),
                None => (to.h / scale).max(fences::STOW_HEIGHT),
            };
            self.widgets.fence_anims.insert(
                slot.index,
                FenceAnim {
                    kind: FenceAnimKind::Flight(morph),
                    started: now,
                    delay_ms: rank as u64 * stagger_ms,
                    duration_ms: fences::STACK_ANIM_DURATION_MS,
                    expanded_h,
                    stowed_h: fences::STOW_HEIGHT,
                    from_bounds: from,
                    to_bounds: to,
                    anim_bounds: rect(to.x, to.y, to.w, (expanded_h * scale).ceil().max(to.h)),
                    final_bounds: to,
                },
            );
        }
    }

    pub fn toggle_fence_stow(&mut self, i: usize) {
        let Some(z) = self.st.cfg.fences.zones.get(i).cloned() else { return };
        if let Some(screen_idx) = self.screen_index_for_zone(i) {
            let screen = &self.screens[screen_idx];
            let mon_key = fences::monitor_stack_key(&screen.m);
            let in_stack = self.st.cfg.fences.monitor_stacks.get(&mon_key).is_some_and(|s| s.active && s.order.iter().any(|id| id == &z.id));
            if in_stack {
                let work = stack_work_area(screen, &self.st);
                let scale = screen.scale;
                let pre_bounds = self.capture_fence_bounds();
                let old_zones = self.st.cfg.fences.zones.clone();
                let mut next_cfg = self.st.cfg.fences.clone();
                if let Some(slots) = fences::toggle_accordion_item(&mut next_cfg, &mon_key, i, work, scale) {
                    if !self.motion.reduced {
                        self.schedule_stack_flight(&pre_bounds, &slots, &old_zones, &next_cfg.zones, scale, 0);
                    }
                    self.widgets.restyle();
                    self.set(move |c| c.fences = next_cfg);
                    if !self.widgets.fence_anims.is_empty() {
                        self.after(Tick::FenceAnim, 0);
                    }
                    self.after(Tick::FenceMarquee, 60);
                    return;
                }
            }
        }
        // Single-zone non-stack mode: keep classic in-place Genie bar stow/expand behavior.
        let target_collapsed = !z.collapsed;
        self.start_fence_transitions(vec![(i, 0)], target_collapsed);
    }

    pub fn stow_all_fences(&mut self, stowed: bool) {
        if self.st.cfg.fences.zones.is_empty() || self.screens.is_empty() {
            return;
        }
        let pre_bounds = self.capture_fence_bounds();
        let old_zones = self.st.cfg.fences.zones.clone();
        let mut next_cfg = self.st.cfg.fences.clone();

        // Capture live screen coordinates for any auto-placed zones before entering stack so stack_home is exact.
        for (i, z) in next_cfg.zones.iter_mut().enumerate() {
            if !z.placed {
                if let Some(&(bounds, _, _)) = pre_bounds.get(&i) {
                    z.x = bounds.x;
                    z.y = bounds.y;
                    z.placed = true;
                }
            }
        }

        // Strict per-monitor isolation: group zones strictly by owning monitor.
        let mut by_screen: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..next_cfg.zones.len() {
            if let Some(si) = self.screen_index_for_zone(i) {
                by_screen.entry(si).or_default().push(i);
            }
        }

        let now = std::time::Instant::now();
        let reduced = self.motion.reduced;
        for (screen_idx, zone_indices) in by_screen {
            let screen = &self.screens[screen_idx];
            let mon_key = fences::monitor_stack_key(&screen.m);
            let work = stack_work_area(screen, &self.st);
            let scale = screen.scale;
            if stowed {
                let slots = fences::enter_monitor_stack(&mut next_cfg, &mon_key, &zone_indices, work, scale);
                if !reduced {
                    self.schedule_stack_flight(&pre_bounds, &slots, &old_zones, &next_cfg.zones, scale, 22);
                }
            } else {
                let restored = fences::exit_monitor_stack(&mut next_cfg, &mon_key, &zone_indices);
                if !reduced {
                    let full_work = super::desktop_widgets::work(screen);
                    for (rank, i) in restored.into_iter().enumerate() {
                        let Some(&(from, _, _)) = pre_bounds.get(&i) else { continue };
                        let Some(nz) = next_cfg.zones.get(i) else { continue };
                        let to = zone_rect(nz, full_work, scale);
                        let was_collapsed = old_zones.get(i).is_some_and(|z| z.collapsed);
                        let morph = if was_collapsed { Some(fences::StowDirection::Expand) } else { None };
                        if morph.is_none() && from == to {
                            continue;
                        }
                        self.widgets.fence_anims.insert(
                            i,
                            FenceAnim {
                                kind: FenceAnimKind::Flight(morph),
                                started: now,
                                delay_ms: rank as u64 * 22,
                                duration_ms: fences::STACK_ANIM_DURATION_MS,
                                expanded_h: (to.h / scale).max(fences::MIN_H),
                                stowed_h: fences::STOW_HEIGHT,
                                from_bounds: from,
                                to_bounds: to,
                                anim_bounds: to,
                                final_bounds: to,
                            },
                        );
                    }
                }
            }
        }

        self.widgets.restyle();
        self.set(move |c| c.fences = next_cfg);
        if !self.widgets.fence_anims.is_empty() {
            self.after(Tick::FenceAnim, 0);
        }
        if stowed {
            self.after(Tick::FenceMarquee, 60);
        }
    }

    pub fn switch_fence_stack_side(&mut self, i: usize, side: smooth_core::config::FenceStackSide) {
        let Some(screen_idx) = self.screen_index_for_zone(i) else { return };
        let screen = &self.screens[screen_idx];
        let mon_key = fences::monitor_stack_key(&screen.m);
        let work = stack_work_area(screen, &self.st);
        let scale = screen.scale;
        let pre_bounds = self.capture_fence_bounds();
        let old_zones = self.st.cfg.fences.zones.clone();
        let mut next_cfg = self.st.cfg.fences.clone();
        let Some(slots) = fences::switch_monitor_stack_side(&mut next_cfg, &mon_key, side, work, scale) else { return };
        if !self.motion.reduced {
            self.schedule_stack_flight(&pre_bounds, &slots, &old_zones, &next_cfg.zones, scale, 18);
        }
        self.widgets.restyle();
        self.set(move |c| c.fences = next_cfg);
        if !self.widgets.fence_anims.is_empty() {
            self.after(Tick::FenceAnim, 0);
        }
    }

    fn start_fence_transitions(&mut self, plan: Vec<(usize, u64)>, target_collapsed: bool) {
        let now = std::time::Instant::now();
        let reduced = self.motion.reduced;
        let direction = if target_collapsed { fences::StowDirection::Stow } else { fences::StowDirection::Expand };
        let mut captured: Vec<(usize, f32, f32)> = Vec::new();

        for &(i, delay_ms) in &plan {
            let Some(z) = self.st.cfg.fences.zones.get(i) else { continue };
            let tile_info = self.widgets.tiles.iter().find(|t| t.content == Content::Fence(i)).map(|t| (t.bounds, t.scale, t.ctx.monitor));
            if let Some((bounds, k, mon)) = tile_info {
                if !z.placed {
                    captured.push((i, bounds.x, bounds.y));
                }
                if !reduced {
                    let area = self.screens.iter().find(|s| s.m.id == mon).map(work).unwrap_or(rect(0.0, 0.0, 3840.0, 2160.0));
                    let mut exp_z = z.clone();
                    exp_z.collapsed = false;
                    if !exp_z.placed {
                        (exp_z.x, exp_z.y, exp_z.placed) = (bounds.x, bounds.y, true);
                    }
                    let mut stowed_z = exp_z.clone();
                    stowed_z.collapsed = true;
                    let expanded_r = zone_rect(&exp_z, area, k);
                    let stowed_r = zone_rect(&stowed_z, area, k);
                    let anim_bounds = rect(expanded_r.x, expanded_r.y, expanded_r.w, expanded_r.h.max(stowed_r.h));
                    let final_bounds = if target_collapsed { stowed_r } else { expanded_r };
                    self.widgets.fence_anims.insert(
                        i,
                        FenceAnim {
                            kind: FenceAnimKind::Genie(direction),
                            started: now,
                            delay_ms,
                            duration_ms: fences::STOW_DURATION_MS,
                            expanded_h: expanded_r.h / k,
                            stowed_h: fences::STOW_HEIGHT,
                            from_bounds: bounds,
                            to_bounds: final_bounds,
                            anim_bounds,
                            final_bounds,
                        },
                    );
                }
            }
        }

        let indices: Vec<usize> = plan.iter().map(|(i, _)| *i).collect();
        self.set(move |c| {
            for (i, x, y) in &captured {
                if let Some(z) = c.fences.zones.get_mut(*i) {
                    z.x = *x;
                    z.y = *y;
                    z.placed = true;
                }
            }
            for &i in &indices {
                if let Some(z) = c.fences.zones.get_mut(i) {
                    z.collapsed = target_collapsed;
                }
            }
        });
        if !self.widgets.fence_anims.is_empty() {
            self.after(Tick::FenceAnim, 0);
        }
        if target_collapsed {
            self.after(Tick::FenceMarquee, 60);
        }
    }

    pub fn step_fence_animations(&mut self) {
        if self.widgets.fence_anims.is_empty() {
            self.cancel(Tick::FenceAnim);
            return;
        }
        let now = std::time::Instant::now();
        let reduced = self.motion.reduced;
        let mut finished = Vec::new();
        let active_keys: Vec<usize> = self.widgets.fence_anims.keys().copied().collect();

        for i in active_keys {
            let Some(&anim) = self.widgets.fence_anims.get(&i) else { continue };
            let settled = anim.settled(now, reduced);
            let Some(tile) = self.widgets.tiles.iter_mut().find(|t| t.content == Content::Fence(i)) else {
                finished.push(i);
                continue;
            };
            if settled {
                let radius = self.st.cfg.fences.zones.get(i).map_or(22.0, zone_radius);
                let _ = tile.set_chrome_hidden(false);
                let _ = tile.place_radius(anim.final_bounds, radius);
                if let Some(screen) = self.screens.iter().find(|s| s.m.id == tile.ctx.monitor) {
                    let _ = tile.style(&self.gfx, &self.st, screen, self.walls.get(&screen.m.id));
                }
                let offset = self.widgets.fence_marquees.get(&i).map_or(0.0, |m| m.offset);
                let hovered = self.widgets.hover.filter(|(win, _)| *win == tile.window.0).map(|(_, idx)| idx);
                let _ = tile.paint_with(&self.st, None, offset, hovered);
                finished.push(i);
            } else {
                match anim.kind {
                    FenceAnimKind::Genie(_) => {
                        if let Some(frame) = anim.sample(now, reduced) {
                            let _ = tile.place_radius(anim.anim_bounds, 22.0);
                            let _ = tile.set_chrome_hidden(true);
                            let _ = tile.paint_with(&self.st, Some(frame), 0.0, None);
                        }
                    }
                    FenceAnimKind::Flight(None) => {
                        let cur = anim.flight_rect(now, reduced);
                        let radius = self.st.cfg.fences.zones.get(i).map_or(22.0, zone_radius);
                        let size_changed = (cur.w - tile.bounds.w).abs() > 0.5 || (cur.h - tile.bounds.h).abs() > 0.5;
                        let _ = tile.set_chrome_hidden(false);
                        let _ = tile.place_radius(cur, radius);
                        if size_changed {
                            let offset = self.widgets.fence_marquees.get(&i).map_or(0.0, |m| m.offset);
                            let _ = tile.paint_with(&self.st, None, offset, None);
                        }
                    }
                    FenceAnimKind::Flight(Some(_)) => {
                        let cur = anim.flight_rect(now, reduced);
                        if let Some(frame) = anim.sample(now, reduced) {
                            let win_h = (anim.expanded_h * tile.scale).ceil().max(cur.h);
                            let _ = tile.place_radius(rect(cur.x.round(), cur.y.round(), cur.w.round(), win_h), 22.0);
                            let _ = tile.set_chrome_hidden(true);
                            let _ = tile.paint_with(&self.st, Some(frame), 0.0, None);
                        }
                    }
                }
            }
        }
        for i in finished {
            self.widgets.fence_anims.remove(&i);
        }
        if self.widgets.fence_anims.is_empty() {
            self.cancel(Tick::FenceAnim);
            crate::uia::publish(self);
            self.after(Tick::FenceMarquee, 60);
        } else {
            self.after(Tick::FenceAnim, 16);
        }
    }

    pub fn step_fence_marquee(&mut self) {
        if !self.visible || !self.covered.is_empty() || !self.st.cfg.look.marquee || self.motion.reduced || !self.st.cfg.fences.enabled {
            self.cancel(Tick::FenceMarquee);
            return;
        }
        let now = std::time::Instant::now();
        let mut any_active = false;
        for tile in &mut self.widgets.tiles {
            let Content::Fence(i) = tile.content else { continue };
            if self.widgets.fence_anims.contains_key(&i) {
                continue;
            }
            let Some(zone) = self.st.cfg.fences.zones.get(i) else { continue };
            if !zone.collapsed {
                self.widgets.fence_marquees.remove(&i);
                continue;
            }
            let bar_w = tile.bounds.w / tile.scale;
            let bar_h = tile.bounds.h / tile.scale;
            let viewport = fences::stowed_title_rect(bar_w, bar_h).w;
            let text_w = self.gfx.shared.measure(&zone.title, 13.5, 600, None).0;
            let hovered = self.widgets.hovered_fence_bar == Some(i);
            let entry = self.widgets.fence_marquees.entry(i).or_insert_with(|| FenceMarquee { last_step: now, ..Default::default() });
            let dt = now.saturating_duration_since(entry.last_step).as_secs_f32().min(0.2);
            entry.last_step = now;
            if !hovered {
                entry.elapsed_s += dt;
            }
            let frame = fences::sample_marquee(text_w, viewport, entry.elapsed_s, hovered, true);
            entry.overflow = frame.overflow;
            if (entry.offset - frame.offset).abs() > 0.15 {
                entry.offset = frame.offset;
                let hovered_spot = self.widgets.hover.filter(|(win, _)| *win == tile.window.0).map(|(_, idx)| idx);
                let _ = tile.paint_with(&self.st, None, entry.offset, hovered_spot);
            }
            if frame.active {
                any_active = true;
            }
        }
        if any_active {
            self.after(Tick::FenceMarquee, 33);
        } else {
            self.cancel(Tick::FenceMarquee);
        }
    }

    pub fn organize_fences_action(&mut self) {
        let Ok(desktop_dir) = crate::project::desktop() else {
            self.say("整理失败", "无法定位系统桌面目录");
            return;
        };
        let snap_path = crate::app::file(crate::fence_organize::SNAPSHOT_FILE);
        let ym = crate::fence_organize::current_ym(self.st.now);
        let prefix = self.st.cfg.general.name.clone();
        let mut fences_cfg = self.st.cfg.fences.clone();
        match crate::fence_organize::organize_desktop(&mut fences_cfg, &desktop_dir, &snap_path, &ym, &prefix, self.st.now) {
            Ok(report) => {
                self.st.fence_undo_available = crate::fence_organize::snapshot_exists(&snap_path);
                if report.classified == 0 && report.renamed == 0 && report.moved == 0 {
                    if report.skipped.is_empty() {
                        self.say("收纳区已整齐", "桌面暂无需要整理的散落项目");
                    } else {
                        self.say("整理完成", &format!("跳过 {} 项被占用或受保护文件", report.skipped.len()));
                    }
                    return;
                }
                self.set(move |c| c.fences = fences_cfg);
                self.save();
                self.st.folders.clear();
                self.st.fence_dirs.clear();
                self.st.fence_meta.clear();
                self.after(Tick::Folders, 0);
                let mut detail = format!("归类 {} 项（重命名 {}，移入 {}）", report.classified, report.renamed, report.moved);
                if !report.skipped.is_empty() {
                    detail.push_str(&format!("，安全跳过 {} 项", report.skipped.len()));
                }
                self.say("一键整理收纳区完成", &detail);
            }
            Err(e) => self.say("一键整理失败", &e),
        }
    }

    pub fn undo_organize_fences_action(&mut self) {
        let snap_path = crate::app::file(crate::fence_organize::SNAPSHOT_FILE);
        let mut fences_cfg = self.st.cfg.fences.clone();
        match crate::fence_organize::undo_organize(&mut fences_cfg, &snap_path) {
            Ok(report) => {
                self.st.fence_undo_available = crate::fence_organize::snapshot_exists(&snap_path);
                self.set(move |c| c.fences = fences_cfg);
                self.save();
                self.st.folders.clear();
                self.st.fence_dirs.clear();
                self.st.fence_meta.clear();
                self.after(Tick::Folders, 0);
                let detail = if report.skipped.is_empty() {
                    format!("已无损还原 {} 项文件与收纳布局", report.restored)
                } else {
                    format!("已还原 {} 项，跳过 {} 项", report.restored, report.skipped.len())
                };
                self.say("已撤销上次整理", &detail);
            }
            Err(e) => self.say("撤销整理失败", &e),
        }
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
        let bar_hover = match *e {
            Ev::Move(h, ..) => self.widgets.tiles.iter().find_map(|t| match t.content {
                Content::Fence(i) if t.window.0 == h && self.st.cfg.fences.zones.get(i).is_some_and(|z| z.collapsed) => Some(i),
                _ => None,
            }),
            Ev::Leave(h) if self.widgets.tiles.iter().any(|t| t.window.0 == h && matches!(t.content, Content::Fence(_))) => None,
            Ev::Lost => None,
            _ => self.widgets.hovered_fence_bar,
        };
        if self.widgets.hovered_fence_bar != bar_hover {
            let resumed = self.widgets.hovered_fence_bar.is_some() && bar_hover.is_none();
            self.widgets.hovered_fence_bar = bar_hover;
            if resumed {
                self.after(Tick::FenceMarquee, 33);
            }
        }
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
        let prev_hover = std::mem::replace(&mut self.widgets.hover, hover);
        // Repaint affected fence tiles immediately so 3-theme button hover glow updates cleanly.
        for win_id in [prev_hover.map(|(w, _)| w), hover.map(|(w, _)| w)].into_iter().flatten() {
            if let Some(tile) = self.widgets.tiles.iter_mut().find(|t| t.window.0 == win_id && matches!(t.content, Content::Fence(_))) {
                if let Content::Fence(idx) = tile.content {
                    if !self.widgets.fence_anims.contains_key(&idx) {
                        let offset = self.widgets.fence_marquees.get(&idx).map_or(0.0, |m| m.offset);
                        let active_spot = hover.filter(|(w, _)| *w == win_id).map(|(_, s)| s);
                        let _ = tile.paint_with(&self.st, None, offset, active_spot);
                    }
                }
            }
        }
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
        let mut zone = Tile::create(&gfx, ctx, 1.25, Content::Fence(0), rect(0.0, 0.0, 400.0, 300.0), 22.0)?;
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
        assert_eq!(zone_rect(z, area, 1.25).h, (fences::STOW_HEIGHT * 1.25).ceil());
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

    #[test]
    fn right_click_routes_stowed_bar_and_preserves_item_menus() {
        let dir = std::env::temp_dir().join(fences::new_zone("rc-dir").id);
        std::fs::create_dir(&dir).unwrap();
        let dir_str = dir.to_string_lossy().into_owned();
        let file_str = dir.join("note.txt").to_string_lossy().into_owned();
        std::fs::write(&file_str, "hi").unwrap();

        // Minimized bar always opens Menu::Fence regardless of spot hit.
        assert_eq!(fence_right_click_menu(2, true, None), Menu::Fence(2));
        assert_eq!(fence_right_click_menu(2, true, Some(&Act::FenceStow(2))), Menu::Fence(2));

        // Expanded zone preserves folder transfer menu and file context menu, and opens Menu::Fence on header/blank.
        assert_eq!(fence_right_click_menu(1, false, Some(&Act::Url(dir_str.clone()))), Menu::Transfer(1, dir_str));
        assert_eq!(fence_right_click_menu(1, false, Some(&Act::Url(file_str.clone()))), Menu::File(file_str));
        assert_eq!(fence_right_click_menu(1, false, None), Menu::Fence(1));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fence_anim_settles_with_zero_idle_and_respects_reduced_motion() {
        let now = std::time::Instant::now();
        let anim = FenceAnim {
            kind: FenceAnimKind::Genie(fences::StowDirection::Stow),
            started: now - std::time::Duration::from_millis(500),
            delay_ms: 35,
            duration_ms: fences::STOW_DURATION_MS,
            expanded_h: 360.0,
            stowed_h: fences::STOW_HEIGHT,
            from_bounds: rect(0.0, 0.0, 480.0, 360.0),
            to_bounds: rect(0.0, 0.0, 480.0, fences::STOW_HEIGHT),
            anim_bounds: rect(0.0, 0.0, 480.0, 360.0),
            final_bounds: rect(0.0, 0.0, 480.0, fences::STOW_HEIGHT),
        };
        assert!(anim.settled(now, false));
        let done = anim.sample(now, false).unwrap();
        assert!(done.settled);
        assert_eq!(done.height, fences::STOW_HEIGHT);

        let delayed = FenceAnim { started: now, delay_ms: 70, ..anim };
        let before_start = delayed.sample(now, false).unwrap();
        assert!(!before_start.settled);
        assert_eq!(before_start.height, 360.0);
        let instant = delayed.sample(now, true).unwrap();
        assert!(instant.settled);
        assert_eq!(instant.height, fences::STOW_HEIGHT);

        let flight = FenceAnim {
            kind: FenceAnimKind::Flight(None),
            started: now - std::time::Duration::from_millis(160),
            delay_ms: 0,
            duration_ms: fences::STACK_ANIM_DURATION_MS,
            expanded_h: fences::STOW_HEIGHT,
            stowed_h: fences::STOW_HEIGHT,
            from_bounds: rect(40.0, 60.0, 380.0, 38.0),
            to_bounds: rect(40.0, 460.0, 380.0, 38.0),
            anim_bounds: rect(40.0, 460.0, 380.0, 38.0),
            final_bounds: rect(40.0, 460.0, 380.0, 38.0),
        };
        assert!(!flight.settled(now, false));
        let mid = flight.flight_rect(now, false);
        assert!(mid.y > 60.0 && mid.y < 460.0);
        assert_eq!(flight.flight_rect(now, true), rect(40.0, 460.0, 380.0, 38.0));
    }
}
