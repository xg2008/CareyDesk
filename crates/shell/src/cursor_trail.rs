//! A small premultiplied DIB follows the live portion of a stroke. The window
//! has no input, activation, timer or full-desktop backing store.
use smooth_core::config::{MaterialTheme as Theme, TrailStrength};
use smooth_platform::util;
use std::time::Instant;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::Power::*,
        UI::{Input::*, WindowsAndMessaging::*},
    },
};

pub fn listen(host: isize, on: bool) -> bool {
    let device = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { util::hwnd(host) } else { HWND::default() } };
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32).is_ok() }
}
pub fn click(l: LPARAM) -> bool {
    let mut raw = RAWINPUT::default();
    let mut n = size_of::<RAWINPUT>() as u32;
    unsafe {
        GetRawInputData(HRAWINPUT(l.0 as _), RID_INPUT, Some((&mut raw as *mut RAWINPUT).cast()), &mut n, size_of::<RAWINPUTHEADER>() as u32) != u32::MAX
            && raw.header.dwType == RIM_TYPEMOUSE.0
            && raw.data.mouse.Anonymous.ulButtons & RI_MOUSE_LEFT_BUTTON_DOWN != 0
    }
}
pub fn saver() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).is_ok() && status.SystemStatusFlag != 0 }
}
pub fn allowed(visible: bool, full: bool, game: bool, saving: bool) -> bool {
    visible && !full && !game && !saving
}

type Pt = (f32, f32);
struct Spark {
    a: Pt,
    b: Pt,
    age: f32,
    ring: bool,
    seed: f32,
}
#[derive(Default)]
struct Stroke {
    points: Vec<Spark>,
    prev: Option<Pt>,
    count: u32,
}
impl Stroke {
    fn tick(&mut self, pt: Pt, dt: f32, scale: f32, drag: bool, click: Option<Pt>, enabled: bool) {
        if !enabled {
            *self = Self::default();
            return;
        }
        self.points.retain_mut(|s| {
            s.age += dt;
            s.age < if s.ring { 0.42 } else { 0.32 }
        });
        if let Some(p) = click {
            self.points.push(Spark { a: p, b: p, age: 0., ring: true, seed: 0. });
        }
        if let Some(a) = self.prev.replace(pt) {
            let len = (pt.0 - a.0).hypot(pt.1 - a.1) / scale;
            if len > 0. && len < 360. && (drag || len > dt.max(0.012) * 980.) {
                self.count = self.count.wrapping_add(1);
                self.points.push(Spark { a, b: pt, age: 0., ring: false, seed: (self.count % 1000) as f32 * 2.4 });
            }
        }
    }
    fn paint(&self, canvas: &mut Canvas, theme: Theme, scale: f32, strength: TrailStrength) {
        let (core, glow, dust) = match theme {
            Theme::MatteObsidian => ([242, 250, 255], [191, 217, 255], [255, 190, 73]),
            Theme::PorcelainWhite => ([203, 148, 64], [225, 181, 97], [152, 174, 199]),
            Theme::TranslucentFrost => ([245, 255, 255], [125, 210, 255], [184, 246, 255]),
        };
        let alpha = if strength == TrailStrength::Subtle { 0.48 } else { 1. };
        for s in &self.points {
            if s.ring {
                let t = s.age / 0.42;
                let r = (4. + 28. * (1. - (1. - t).powi(2))) * scale;
                let n = (r * 6.3).ceil() as usize;
                for i in 0..n {
                    let (x, y) = (i as f32 * std::f32::consts::TAU / n as f32).sin_cos();
                    let a = alpha * (1. - t).powi(2);
                    canvas.spot((s.a.0 + x * r, s.a.1 + y * r), 1.6 * scale, core, a / scale);
                    canvas.spot((s.a.0 + x * r * 0.85, s.a.1 + y * r * 0.85), 3. * scale, dust, a * 0.32 / scale);
                }
                continue;
            }
            let t = s.age / 0.32;
            let fade = (1. - t).powf(1.45) * alpha;
            let (dx, dy) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
            let steps = dx.hypot(dy).ceil() as usize;
            for i in 0..steps {
                let f = i as f32 / steps as f32;
                let p = (s.a.0 + dx * f, s.a.1 + dy * f);
                let mist = if theme == Theme::TranslucentFrost { 7. } else { 4.5 };
                canvas.spot(p, mist * scale, glow, fade * 0.095 / scale);
                canvas.spot(p, (1.1 + 0.85 * (1. - t)) * scale, core, fade * 0.98 / scale);
            }
            let flakes = if theme == Theme::PorcelainWhite { 1 } else { 4 };
            for i in 0..flakes {
                let f = (i as f32 + 0.5) / flakes as f32;
                let (x, y) = (s.seed + f * 8.).sin_cos();
                let spread = (4. + t * 19.) * scale;
                let p = (s.a.0 + dx * f + x * spread, s.a.1 + dy * f + y * spread);
                canvas.spot(p, 4.3 * scale, dust, fade * 0.34);
                canvas.spot(p, (1.45 + f) * scale, dust, fade);
            }
        }
    }
}
struct Canvas<'a> {
    buf: &'a mut [u8],
    w: i32,
    h: i32,
    origin: Pt,
}
impl Canvas<'_> {
    fn spot(&mut self, p: Pt, r: f32, col: [u8; 3], opacity: f32) {
        let (x, y) = (p.0 - self.origin.0, p.1 - self.origin.1);
        for j in ((y - r).floor() as i32).max(0)..((y + r).ceil() as i32).min(self.h) {
            for i in ((x - r).floor() as i32).max(0)..((x + r).ceil() as i32).min(self.w) {
                let f = 1. - ((i as f32 + 0.5 - x).powi(2) + (j as f32 + 0.5 - y).powi(2)) / (r * r);
                if f <= 0. {
                    continue;
                }
                let a = opacity * f * f;
                let at = ((j * self.w + i) * 4) as usize;
                for (v, c) in self.buf[at..at + 4].iter_mut().zip([col[2], col[1], col[0], 255]) {
                    *v = (*v as f32 * (1. - a) + c as f32 * a + 0.5) as u8;
                }
            }
        }
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
impl Window {
    fn new() -> Result<Self> {
        unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("Static"),
                w!("CareyDesk.Trail"),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .map(Self)
        }
    }
    fn paint(&self, s: &Stroke, m: Theme, scale: f32, strength: TrailStrength) -> Result<()> {
        let end = s.points.last().unwrap().b;
        let (mut x, mut y, mut u, mut v) = (end.0, end.1, end.0, end.1);
        for p in s.points.iter().flat_map(|s| [s.a, s.b]) {
            x = x.min(p.0);
            y = y.min(p.1);
            u = u.max(p.0);
            v = v.max(p.1);
        }
        let border = 37. * scale;
        // Bound allocations even when input jumps between distant displays.
        let left = (x - border).max(end.0 - 480. * scale).floor();
        let top = (y - border).max(end.1 - 480. * scale).floor();
        let w = ((u + border).min(end.0 + 480. * scale) - left).ceil() as i32;
        let h = ((v + border).min(end.1 + 480. * scale) - top).ceil() as i32;
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        unsafe {
            let mut pixels = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut pixels, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            let buf = std::slice::from_raw_parts_mut(pixels.cast::<u8>(), (w * h * 4) as usize);
            buf.fill(0);
            s.paint(&mut Canvas { buf, w, h, origin: (left, top) }, m, scale, strength);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let result = UpdateLayeredWindow(
                self.0,
                None,
                Some(&POINT { x: left as i32, y: top as i32 }),
                Some(&SIZE { cx: w, cy: h }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            result
        }
    }
    fn show(&self, s: &Stroke, m: Theme, scale: f32, strength: TrailStrength) -> Result<()> {
        self.paint(s, m, scale, strength)?;
        unsafe {
            if !IsWindowVisible(self.0).as_bool() {
                let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
            }
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Trail {
    stroke: Stroke,
    window: Option<Window>,
    last: Option<Instant>,
    click: Option<Pt>,
}
impl Trail {
    pub fn press(&mut self) {
        let (x, y) = util::cursor();
        self.click = Some((x as f32, y as f32));
    }
    pub fn frame(&mut self, m: Theme, scale: f32, strength: TrailStrength) -> bool {
        let (x, y) = util::cursor();
        let drag = unsafe { KeyboardAndMouse::GetAsyncKeyState(KeyboardAndMouse::VK_LBUTTON.0 as i32) < 0 };
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0., |t| now.duration_since(t).as_secs_f32());
        self.stroke.tick((x as f32, y as f32), dt, scale, drag, self.click.take(), true);
        if self.stroke.points.is_empty() {
            self.window = None;
            return false;
        }
        if self.window.is_none() {
            self.window = Window::new().ok();
        }
        if self.window.as_ref().is_none_or(|w| w.show(&self.stroke, m, scale, strength).is_err()) {
            *self = Self::default();
            return false;
        }
        true
    }
}

/// Replay a drag through the same rasterizer as the layered window.
pub fn preview(theme: Theme) -> Vec<u8> {
    let mut buf = vec![0; 432 * 184 * 4];
    let mut s = Stroke::default();
    for i in 0..=19 {
        let t = i as f32 / 19.;
        let pt = (35. + 328. * t, 118. - 49. * t + 37. * (std::f32::consts::TAU * t).sin());
        s.tick(pt, 1. / 60., 2., true, None, true);
    }
    for point in &mut s.points {
        point.age *= 0.72;
    }
    s.points.push(Spark { a: (363., 69.), b: (363., 69.), age: 0.104, ring: true, seed: 0. });
    s.paint(&mut Canvas { buf: &mut buf, w: 432, h: 184, origin: (0., 0.) }, theme, 2., TrailStrength::Standard);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_layer_uses_premultiplied_pixels_and_passes_input() -> Result<()> {
        let w = Window::new()?;
        let mut s = Stroke::default();
        s.tick((-50., 20.), 0.016, 2., true, Some((-50., 20.)), true);
        s.tick((-10., 30.), 0.016, 2., true, None, true);
        for &m in Theme::ALL {
            w.paint(&s, m, 2., TrailStrength::Standard)?;
            let pixels = preview(m);
            assert!(pixels.chunks_exact(4).any(|p| p[3] > 128));
            assert!(pixels.chunks_exact(4).all(|p| p[..3].iter().all(|v| *v <= p[3])));
        }
        unsafe {
            let mask = WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            assert_eq!(GetWindowLongW(w.0, GWL_EXSTYLE) as u32 & mask.0, mask.0);
            assert!(!IsWindowVisible(w.0).as_bool());
        }
        Ok(())
    }
    #[test]
    fn idle_drag_click_and_suspend() {
        let mut s = Stroke::default();
        for x in 0..10 {
            s.tick((x as f32, 0.), 0.016, 1., false, None, true);
        }
        assert!(s.points.is_empty());
        s.tick((51., 0.), 0.016, 1., false, None, true);
        s.tick((52., 0.), 0.016, 1., true, Some((52., 0.)), true);
        assert_eq!(s.points.len(), 3);
        for _ in 0..30 {
            s.tick((52., 0.), 0.016, 1., true, None, true);
        }
        assert!(s.points.is_empty());
        for bits in 0..16 {
            let ok = allowed(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            s.tick((50., 0.), 0.016, 1., false, Some((50., 0.)), ok);
            assert_eq!(s.points.is_empty(), bits != 1);
        }
    }
}
