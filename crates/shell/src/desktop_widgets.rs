//! Owned, non-activating composition targets. Like the overlay windows, their
//! WndProc only queues input. All configuration and drawing run on the UI thread.
use crate::{
    acts::At,
    app::App,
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

struct Tile {
    kind: Widget,
    size: WidgetSize,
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
        // Disconnect composition on the UI thread while the target HWND still exists.
        let _ = self.target.Close();
    }
}

impl Tile {
    fn new(gfx: &Rc<Gfx>, ctx: Ctx, k: f32, item: &DesktopWidgetPlacement, bounds: Rect) -> Result<Self> {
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
        Ok(Self { kind: item.kind, size: item.size, scale: k, ctx, bounds, spots: vec![], layer, glass, target, window })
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
        let (w, h) = view::size(self.kind, self.size);
        self.layer.paint(w, h, self.scale, |p| {
            let mut ui = Ui::new(p, st, self.ctx);
            view::draw(&mut ui, self.kind, self.size);
            self.spots = ui.out.spots;
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.spots.iter().position(|s| s.r.contains(x as f32 / self.scale, y as f32 / self.scale))
    }
    fn place(&mut self, r: Rect) -> Result<()> {
        unsafe {
            SetWindowPos(hwnd(self.window.0), None, r.x as i32, r.y as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)?;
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
}

#[derive(Default)]
pub struct DesktopWidgets {
    tiles: Vec<Tile>,
    press: Option<Press>,
    restyle: bool,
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
    let mut r = snapped(item, area, k);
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

impl DesktopWidgets {
    pub fn has(&self, kind: Widget) -> bool {
        self.tiles.iter().any(|t| t.kind == kind)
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
        self.tiles.retain(|t| !screens.is_empty() && items.iter().any(|i| i.enabled && i.kind == t.kind && i.size == t.size));
        if !items.iter().any(|i| i.enabled) || screens.is_empty() {
            return Ok(());
        }
        if dirty != topic::ALL && !self.restyle {
            for t in &mut self.tiles {
                if dirty & view::topics(t.kind) != 0 {
                    t.paint(st)?;
                }
            }
            return Ok(());
        }
        let mut used = vec![];
        let area = work(&screens[0]);
        // Reserve manually placed tiles before laying out the remaining defaults.
        for auto in [false, true] {
            for item in items.iter().filter(|w| w.enabled && (!w.placed && (w.x, w.y) == (0.0, 0.0)) == auto) {
                let screen = if auto { &screens[0] } else { screens.iter().find(|s| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32).contains(item.x, item.y)).unwrap_or(&screens[0]) };
                let r = if auto { automatic(item, area, screen.scale, &used) } else { snapped(item, work(screen), screen.scale) };
                used.push(r);
                self.tiles.retain(|t| t.kind != item.kind || (t.scale == screen.scale && t.ctx.monitor == screen.m.id));
                if let Some(t) = self.tiles.iter_mut().find(|t| t.kind == item.kind) {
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
                    let mut t = Tile::new(gfx, screen.ctx, screen.scale, item, r)?;
                    t.style(gfx, st, screen, walls.get(&screen.m.id))?;
                    t.paint(st)?;
                    win::visible(t.window.0, true);
                    survive_show_desktop(hwnd(t.window.0));
                    self.tiles.push(t);
                }
            }
        }
        self.restyle = false;
        Ok(())
    }
}

impl App {
    pub fn widget_input(&mut self, e: &Ev) -> bool {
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
        let kind = t.kind;
        let Some(screen) = self.screens.iter().find(|s| s.m.id == t.ctx.monitor) else {
            return true;
        };
        let (px, py) = screen.point(t.bounds.x as i32 + x - screen.m.x, t.bounds.y as i32 + y - screen.m.y);
        let at = At { monitor: t.ctx.monitor, slot: Slot::Sheet, from: rect(px, py, 0.0, 0.0), x: px, y: py };
        match *e {
            Ev::Release(_, Button::Right, ..) if self.widgets.press.is_none() => self.open_menu(What::Menu(Menu::DesktopWidget(kind)), at.monitor, px, py),
            Ev::Press(_, Button::Left, ..) => {
                self.widgets.press = Some(Press { window: h, grab: (x, y), spot: t.hit(x, y), moved: false });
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
                    let proposed = DesktopWidgetPlacement {
                        kind,
                        size: t.size,
                        x: x as f32 - p.grab.0 as f32 * ratio,
                        y: y as f32 - p.grab.1 as f32 * ratio,
                        ..Default::default()
                    };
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
    }
}
