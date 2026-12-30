//! Bottom dock materials and reusable Direct2D primitives. All layout stays in DIPs.
mod sculpture;
use crate::state::State;
use crate::ui::{letter, Ui};
pub use sculpture::Sculpture;
use smooth_compose::painter::{Align, Bitmap, Painter};
use smooth_core::color::{rgb, Color, GlassPreset, Palette};
use smooth_core::config::MaterialTheme::{self, *};
use smooth_core::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};

impl State {
    pub fn material(&self) -> MaterialTheme {
        self.cfg.bar.material_mode.resolve(self.look.dark, self.cfg.bar.prefer_frost)
    }
}

pub fn palette(m: MaterialTheme) -> Palette {
    let mut c = Palette::new(m != PorcelainWhite, if m == PorcelainWhite { rgb(0x3359ad) } else { rgb(0xf3cf97) }, 0.76);
    (c.tint, c.rim, c.text) = match m {
        MatteObsidian => ((rgb(0x151820), rgb(0x1e222b)), Color::WHITE.alpha(0.29), rgb(0xf3f5fc)),
        PorcelainWhite => ((Color::WHITE, rgb(0xf2f4f8)), rgb(0xc9d0db), rgb(0x222936)),
        TranslucentFrost => {
            c.preset = GlassPreset::LiquidGlassDark;
            c.accent = rgb(0xbbeaff);
            ((rgb(0x283950).alpha(0.74), rgb(0x152438).alpha(0.81)), Color::WHITE.alpha(0.57), Color::WHITE)
        }
    };
    c.on_accent = if c.accent.contrast(Color::WHITE) > c.accent.contrast(rgb(0x101014)) { Color::WHITE } else { rgb(0x101014) };
    c.dim = c.text.mix(c.tint.1, 0.16).alpha(1.);
    c.faint = c.text.mix(c.tint.1, 0.24).alpha(1.);
    c.solid = c.tint.1.alpha(1.);
    c
}

pub fn draw_tactile_pill(p: &Painter, r: Rect, m: MaterialTheme) {
    relief(p, r, m, r.h.min(r.w) * 0.5)
}

pub const DEPTH: f32 = 0.42;
pub const CARD_RADIUS: f32 = 8.;

pub fn relief_colors(m: MaterialTheme) -> (Color, Color, Color) {
    let (edge, hi, lo) = match m {
        MatteObsidian => (0x515966, 0x353b47, 0x20232c),
        PorcelainWhite => (0xd4d9e2, 0xffffff, 0xe7ebf2),
        TranslucentFrost => (0x9abedc, 0x68829e, 0x293951),
    };
    let a = if m == TranslucentFrost { 0.55 } else { 1. };
    (rgb(edge).alpha(0.72), rgb(hi).alpha(a), rgb(lo).alpha(a))
}

pub fn relief(p: &Painter, r: Rect, m: MaterialTheme, q: f32) {
    let (edge, hi, lo) = relief_colors(m);
    for i in 1..=3 {
        let s = i as f32 * DEPTH;
        p.fill(r.inset(-s, -s).offset(0., s), q + s, Color::BLACK.alpha(0.042));
    }
    p.fill_gradient(r, q, &[(0., hi), (0.58, hi.mix(lo, 0.68)), (1., lo)], false);
    p.stroke(r, q, 0.75, edge);
    p.line((r.x + q.min(r.w * 0.45), r.y + 0.8), (r.right() - q.min(r.w * 0.45), r.y + 0.8), 1. / p.scale, Color::WHITE.alpha(0.36));
}

pub fn well_colors(m: MaterialTheme) -> (Color, Color, Color, Color) {
    let (shadow, mid, bottom, lip) = match m {
        MatteObsidian => (0x030409, 0x10131a, 0x2a3040, 0x818b9b),
        PorcelainWhite => (0xb0bbc9, 0xe4e9f1, 0xf8faff, 0xffffff),
        TranslucentFrost => (0x08152a, 0x324766, 0x6c94b6, 0xcfedff),
    };
    let a = if m == TranslucentFrost { 0.64 } else { 1. };
    (rgb(shadow), rgb(mid).alpha(a), rgb(bottom).alpha(a), rgb(lip))
}

pub fn draw_recessed_well(p: &Painter, r: Rect, m: MaterialTheme) {
    let q = r.h.min(r.w) * 0.5;
    let (shadow, mid, bottom, lip) = well_colors(m);
    p.fill_gradient(r, q, &[(0., shadow), (0.56, mid), (1., lip)], false);
    let inset = (q * 0.064).max(0.85);
    p.fill_gradient(r.inset(inset, inset), q, &[(0., shadow.alpha(mid.a)), (0.28, mid), (0.72, mid.mix(bottom, 0.42)), (1., bottom)], false);
    p.arc(r.cx(), r.cy(), q - inset * 0.6, inset * 0.68, 0.34, 0.66, Color::WHITE.alpha(if m == MatteObsidian { 0.23 } else { 0.82 }));
    if m == TranslucentFrost {
        p.arc(r.cx(), r.cy(), q - inset * 1.7, inset * 0.45, 0.38, 0.54, rgb(0xa3ecff).alpha(0.82));
    }
}

pub fn draw_shimmer_text(p: &Painter, s: &str, r: Rect, size: f32, c: Color, frame: Frame) {
    let style = Ui::style(size, 600, c, Align::Center);
    if frame.energy <= 0. || r.w <= 0. {
        return p.text(s, r, style);
    }
    let half = (r.w * 0.32).clamp(14., 44.);
    let x = r.x - half + (r.w + 2. * half) * frame.phase;
    let (shine, peak) = if c.luminance() > 0.5 { (rgb(0xf9c870), Color::WHITE) } else { (rgb(0x3849ac), rgb(0x5470c0)) };
    let strength = frame.energy.min(1.);
    p.gradient_text(s, r, style, &[(0., c), (0.33, c.mix(shine, strength * 0.92)), (0.53, c.mix(peak, strength * 0.94)), (0.76, c.mix(shine, strength * 0.68)), (1., c)], x - half, x + half);
}

pub fn draw_sculpture(p: &Painter, r: Rect, kind: Sculpture, phase: f32, full: bool) {
    let n = (p.scale * r.w.min(r.h)).ceil().clamp(1., 512.) as u32;
    let b = Bitmap::new(n, n, sculpture::raster(kind, phase, full, n));
    p.image_fit(&b, r, 1.);
}

#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub phase: f32,
    pub energy: f32,
}

const PERIOD: Duration = Duration::from_nanos(16_666_667);
/// No global timer. The host sleeps until the earliest active sprite deadline.
#[derive(Default)]
pub struct Motion {
    pub frame: Frame,
    velocity: f32,
    last: Option<Instant>,
    next: Option<Instant>,
}
impl Motion {
    /// A tap can finish without a prior hover (touch or keyboard).
    pub fn impulse(&mut self, now: Instant) {
        self.velocity = 9.;
        self.next = Some(now);
    }
    pub fn advance(&mut self, now: Instant, active: bool) -> (bool, Option<Instant>) {
        if !active && self.next.is_none() {
            return (false, None);
        }
        if self.next.is_some_and(|t| now < t) {
            return (false, self.next);
        }
        let dt = self.last.replace(now).map_or(1. / 60., |t| now.saturating_duration_since(t).as_secs_f32().min(0.066));
        let goal = if active { 1. } else { 0. };
        // Integrate in bounded substeps even after a dropped frame.
        let steps = (dt * 120.).ceil().max(1.) as i32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.velocity += ((goal - self.frame.energy) * 310. - self.velocity * 25.) * h;
            self.frame.energy += self.velocity * h;
        }
        self.frame.phase = (self.frame.phase + dt * self.frame.energy.max(0.) / 2.8).fract();
        if !active && self.frame.energy.abs() < 0.002 && self.velocity.abs() < 0.03 {
            self.frame.energy = 0.;
            self.velocity = 0.;
            self.next = None;
            self.last = None;
        } else {
            let due = self.next.unwrap_or(now) + PERIOD;
            self.next = Some(if due <= now { now + PERIOD } else { due });
        }
        (true, self.next)
    }
}

#[derive(Clone)]
pub struct AppIcon(pub Option<Rc<Bitmap>>);
impl PartialEq for AppIcon {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}
pub const CAPTION_MARK: f32 = 34.;
pub const CAPTION_GAP: f32 = 3.;

#[derive(Clone, PartialEq)]
pub enum Content {
    Greeting(String),
    Shortcut(Sculpture, &'static str, bool),
    Tool(Sculpture, bool),
    App(AppIcon, String, Option<String>),
    Caption { kind: Sculpture, text: String, playing: bool, size: f32, fade: f32 },
}
#[derive(Clone, PartialEq)]
pub struct Tile(pub MaterialTheme, pub Content);
impl Tile {
    pub fn active(&self) -> bool {
        matches!(self.1, Content::Caption { playing: true, .. })
    }
    pub fn draw(&self, p: &Painter, mut r: Rect, frame: Frame) {
        let m = self.0;
        let c = palette(m);
        match &self.1 {
            Content::Greeting(s) => draw_shimmer_text(p, s, r, 16., c.text, frame),
            Content::Caption { kind, text, size, fade, .. } => {
                let d = r.w.min(r.h - 1.).min(CAPTION_MARK);
                if d >= 25. {
                    let a = r.cut_left(d).center(d, d);
                    draw_recessed_well(p, a, m);
                    draw_sculpture(p, a.inset(1., 1.), *kind, frame.phase, true);
                    r.cut_left(CAPTION_GAP);
                }
                if r.w > 6. {
                    draw_shimmer_text(p, text, r, *size, c.text.alpha(*fade), frame);
                }
            }
            Content::Shortcut(kind, name, on) => {
                let cell = r.inset(2., 2.);
                relief(p, cell, m, 16.);
                if *on {
                    p.stroke(cell, 16., 1.5, c.accent);
                }
                let disk = rect(cell.cx() - 16., cell.y + 2., 32., 32.);
                draw_recessed_well(p, disk, m);
                draw_sculpture(p, disk.inset(1., 1.), *kind, frame.phase, true);
                let size = 12. * (cell.w / (p.measure(name, 12., 500) + 6.)).min(1.);
                p.text(name, rect(cell.x, cell.y + 34., cell.w, 21.), Ui::style(size, 500, c.text, Align::Center));
            }
            Content::Tool(kind, full) => {
                draw_recessed_well(p, r, m);
                draw_sculpture(p, r.inset(1., 1.), *kind, frame.phase, *full);
            }
            Content::App(icon, name, badge) => {
                let a = r.inset(4., 4.);
                draw_recessed_well(p, a, m);
                let d = a.w * 0.72;
                let pic = a.center(d, d);
                if let Some(b) = &icon.0 {
                    p.image_fit(b, pic, 1.)
                } else {
                    letter(p, &c, name, pic)
                }
                if frame.energy > 0. {
                    let x = a.x - a.w * 0.5 + 2. * a.w * frame.phase;
                    let clear = Color::WHITE.alpha(0.);
                    p.gradient_rect(a, a.h * 0.5, &[(0., clear), (0.5, Color::WHITE.alpha(0.42 * frame.energy)), (1., clear)], (x - a.w * 0.27, a.cy()), (x + a.w * 0.27, a.cy() + a.w * 0.2));
                }
                if let Some(v) = badge {
                    ruby(p, r, v);
                }
            }
        }
    }
}
fn ruby(p: &Painter, r: Rect, v: &str) {
    let h = if v.is_empty() { 10. } else { 14. };
    let w = if v.is_empty() { h } else { (p.measure(v, 9., 700) + 6.).max(h) };
    let a = rect(r.x + 0.5, r.y + 0.5, w, h);
    p.fill(a.offset(0., 1.), h * 0.5, Color::BLACK.alpha(0.48));
    p.fill_gradient(a, h * 0.5, &[(0., rgb(0xff8c94)), (0.36, rgb(0xff2844)), (1., rgb(0xa20826))], false);
    p.stroke(a, h * 0.5, 0.7, rgb(0xffb0ab));
    p.circle(a.x + 3.4, a.y + 2.5, 1., Color::WHITE.alpha(0.75));
    p.text(v, a, Ui::style(9., 700, Color::WHITE, Align::Center));
}

#[cfg(test)]
mod tests {
    use super::*;
    use Sculpture::*;

    #[test]
    fn phases_have_geometry_and_premultiplied_edges() {
        for kind in [OrbitRingPearl, CubeMatrix3x3, StackedGlassDiscs, FacetedOctahedronGold, CloudOrbit, LiquidMercuryBlobs, NewtonsCradle, InfinityTrackBeads, LavenderTrefoilKnot] {
            for size in [24, 42, 96] {
                let mut prev = vec![];
                for phase in [0., 0.18, 0.41, 0.72] {
                    let pixels = sculpture::raster(kind, phase, true, size);
                    assert_eq!(pixels.len(), (size * size * 4) as usize);
                    assert!(pixels.chunks_exact(4).filter(|p| p[3] > 160).count() > (size * size / 20) as usize, "{kind:?}");
                    assert!(pixels.chunks_exact(4).all(|p| p[..3].iter().all(|ch| *ch <= p[3])));
                    for (i, p) in pixels.chunks_exact(4).enumerate() {
                        let n = size as usize;
                        if i < n || i >= n * (n - 1) || i % n == 0 || i % n == n - 1 {
                            assert!(p[3] < 155, "clipped {kind:?} {phase} {i}");
                        }
                    }
                    assert!(prev != pixels, "motionless {kind:?}");
                    prev = pixels;
                }
            }
        }
        assert_ne!(sculpture::raster(LiquidMercuryBlobs, 0., true, 48), sculpture::raster(LiquidMercuryBlobs, 0., false, 48));
    }

    #[test]
    fn wake_throttle_decay_sleep_and_wake_again() {
        let mut clock = Motion::default();
        let start = Instant::now();
        assert_eq!(clock.advance(start, false), (false, None));
        for i in 0..60 {
            let now = start + PERIOD * i;
            assert_eq!(clock.advance(now, true), (true, Some(now + PERIOD)));
            assert_eq!(clock.advance(now + Duration::from_millis(4), true), (false, Some(now + PERIOD)));
        }
        assert!((clock.frame.energy - 1.).abs() < 0.01);
        assert!(clock.frame.phase > 0.25);
        for i in 60..120 {
            clock.advance(start + PERIOD * i, false);
        }
        assert_eq!(clock.frame.energy, 0.);
        assert_eq!(clock.advance(start + Duration::from_secs(600), false), (false, None));
        clock.impulse(start + Duration::from_secs(600));
        assert!(clock.advance(start + Duration::from_secs(600), false).1.is_some());
        assert!(clock.advance(start + Duration::from_secs(601), true).0);
    }

    #[test]
    fn frost_text_survives_both_wallpaper_extremes() {
        let c = palette(TranslucentFrost);
        for tint in [c.tint.0, c.tint.1] {
            for wall in [Color::BLACK, Color::WHITE] {
                let background = wall.mix(tint, tint.a);
                assert!(c.text.contrast(background) > 4.5);
            }
        }
    }
}

#[test]
fn panel_contrast_across_materials() {
    use crate::state::{Page, What};
    let mut st = crate::render::demo(false, None, None);
    for &m in MaterialTheme::ALL {
        st.cfg.bar.material_mode = smooth_core::config::MaterialMode::Manual(m);
        use crate::state::{Menu, Quick};
        for w in Page::ALL.into_iter().map(What::Settings).chain([
            What::Quick(Quick::Main),
            What::Quick(Quick::Tray),
            What::Quick(Quick::Wifi),
            What::Quick(Quick::Sound),
            What::Tip("Wallpaper Engine".into()),
            What::Tip("文件\n左键\n右键".into()),
            What::LayoutEditor,
            What::Search,
            What::Menu(Menu::Players),
            What::Menu(Menu::Cloud),
            What::Menu(Menu::InstallCatalogApp(2)),
            What::Menu(Menu::Files),
            What::Menu(Menu::Material),
            What::Player { fullscreen: true },
            What::Player { fullscreen: false },
            What::ConfirmUninstall,
            What::Drawer,
            What::Home,
            What::Clips,
            What::PowerDialog(crate::energy::Dialog::Warning),
            What::PowerDialog(crate::energy::Dialog::Off),
            What::PowerDialog(crate::energy::Dialog::Timer),
        ]) {
            assert!(crate::views::tactile(&w));
            let c = palette(st.material());
            for bg in [c.tint.0, c.tint.1, c.solid] {
                for fg in [c.text, c.faint, c.dim] {
                    assert!(fg.contrast(bg) >= 4.5, "{m:?} {}", fg.contrast(bg));
                }
            }
            assert!(c.on_accent.contrast(c.accent) >= 4.5);
        }
    }
}
