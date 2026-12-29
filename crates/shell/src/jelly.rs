//! Cached premultiplied glass plates. Composition moves the finished sprite, including its badge.
use crate::ui::Ui;
use smooth_compose::{Align, Bitmap, Painter};
use smooth_core::{
    color::{rgb, Color, Palette},
    rect, Rect,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::{Rc, Weak},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Drawer,
    Layout(bool),
    Search,
    Files,
    Bin(bool),
}
impl Tool {
    fn tint(self) -> Color {
        rgb(match self {
            Self::Drawer => 0x8061ef,
            Self::Layout(true) => 0x10bc83,
            Self::Layout(false) => 0x317dea,
            Self::Search => 0x0aafc5,
            Self::Files => 0xf69b20,
            Self::Bin(false) => 0x7093b8,
            Self::Bin(true) => 0x16ab95,
        })
    }
}

#[derive(Clone)]
enum Mark {
    Tool(Tool),
    Image(Rc<Bitmap>, bool),
    Initial(String),
}
#[derive(Clone)]
pub struct Tile {
    plate: Rc<Bitmap>,
    mark: Mark,
    badge: Option<String>,
}
impl PartialEq for Tile {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.plate, &other.plate)
            && self.badge == other.badge
            && match (&self.mark, &other.mark) {
                (Mark::Tool(a), Mark::Tool(b)) => a == b,
                (Mark::Image(a, _), Mark::Image(b, _)) => Rc::ptr_eq(a, b),
                (Mark::Initial(a), Mark::Initial(b)) => a == b,
                _ => false,
            }
    }
}

// Ignore transparent padding and weight chromatic pixels over white paper and black outlines.
// Hue buckets keep complementary colours from averaging to grey.
fn dominant(b: &Bitmap) -> Color {
    let mut bins = [(0f32, Color::BLACK); 24];
    let (mut light, mut mass) = (0., 0.);
    for p in b.bgra.chunks_exact(4).filter(|p| p[3] >= 96) {
        let a = p[3] as f32;
        let c = Color { r: p[2] as f32 / a, g: p[1] as f32 / a, b: p[0] as f32 / a, a: 1. };
        let (h, s, l) = c.hsl();
        light += l * a;
        mass += a;
        let chroma = s * (1. - (2. * l - 1.).abs());
        if chroma > 0.13 {
            let (sum, avg) = &mut bins[((h / 15.).round() as usize) % 24];
            let weight = a * chroma;
            *sum += weight;
            *avg = avg.mix(c, weight / *sum);
        }
    }
    let (score, best) = bins.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    if score <= mass * 0.018 {
        return if light > mass * 0.58 { rgb(0xb0c6dc) } else { rgb(0x404961) };
    }
    let (h, s, l) = best.hsl();
    Color::from_hsl(h, s.clamp(0.46, 0.80), l.clamp(0.48, 0.65))
}

fn opaque_corners(b: &Bitmap) -> bool {
    let (w, h) = (b.w as usize, b.h as usize);
    w > 0 && h > 0 && [0, w - 1, w * (h - 1), w * h - 1].into_iter().all(|i| b.bgra[4 * i + 3] >= 224)
}

struct Entry {
    key: String,
    source: Option<Weak<Bitmap>>,
    dark: bool,
    pixels: u32,
    size: f32,
    tint: Option<Color>,
    plate: Rc<Bitmap>,
}
// Release uploaded D2D bitmaps with their owning UI, before COM tears down the thread.
#[derive(Default)]
pub struct Cache(RefCell<VecDeque<Entry>>);
impl Cache {
    fn cached(&self, key: &str, source: Option<&Rc<Bitmap>>, tint: Option<Color>, dark: bool, size: f32, scale: f32) -> Rc<Bitmap> {
        let pixels = ((size + 10.) * scale * 2.).ceil().clamp(32., 320.) as u32;
        let mut cache = self.0.borrow_mut();
        let found =
            cache.iter().position(|e| e.key == key && e.pixels == pixels && e.size == size && e.dark == dark && e.tint == tint && e.source.as_ref().map(Weak::as_ptr) == source.map(Rc::as_ptr));
        let entry = match found {
            Some(i) => cache.remove(i).unwrap(),
            None => {
                let base = tint.or_else(|| source.map(|b| dominant(b))).unwrap_or(rgb(0x647cbb));
                let plate = plate(pixels, size, if dark { base } else { base.mix(Color::WHITE, 0.08) });
                Entry { key: key.into(), source: source.map(Rc::downgrade), dark, pixels, size, tint, plate }
            }
        };
        let result = entry.plate.clone();
        cache.push_front(entry);
        cache.truncate(96);
        result
    }
}

fn smooth(t: f32) -> f32 {
    let v = t.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

// Fourth-order superellipse. All distances are in logical units so the rim stays crisp at fractional DPI.
fn plate(n: u32, size: f32, base: Color) -> Rc<Bitmap> {
    let mut bgra = Vec::with_capacity((n * n * 4) as usize);
    let step = (size + 10.) / n as f32;
    let unit = |i: u32| ((i as f32 + 0.5) * step - 5.) / size;
    let ice = base.mix(Color::WHITE, 0.78);
    for j in 0..n {
        let y = unit(j);
        let v = 2. * y - 1.;
        for i in 0..n {
            let x = 2. * unit(i) - 1.;
            let distance = (1. - (x.powi(4) + v.powi(4)).sqrt().sqrt()) * size * 0.5;
            let edge = smooth(distance / step + 0.5);
            let arc = y + 0.15 * x * x;
            let shine = smooth((0.405 - arc) / 0.19) * smooth(distance / 1.6);
            let focus = smooth((y - 0.855) / 0.095) * smooth(distance / 1.8);
            let side = smooth(1. - distance / 3.0);
            let rim = smooth((1.35 - distance) / 0.8);
            let mut body = base.mix(Color::BLACK, (0.21 * y + 0.13 * side).clamp(0., 0.5));
            body = body.mix(ice, 0.30 * smooth(1. - y * 1.8) + 0.38 * focus);
            body = body.mix(Color::WHITE, shine * (0.38 - 0.09 * x) + rim * (0.31 + 0.52 * smooth(1. - y * 2.)));
            let glint = smooth(1. - ((x + 0.34) / 0.55).powi(2) - ((y - 0.088) / 0.055).powi(2));
            body = body.mix(Color::WHITE, 0.55 * glint);
            let shadow = smooth(1. - (-distance).max(0.) / 4.5) * smooth((y - 0.25) * 1.6);
            let transmitted = smooth(1. - x * x) * smooth(1. - ((y - 1.02) / 0.115).powi(2));
            let back = Color::BLACK.mix(base, transmitted);
            let a = (0.34 * shadow + 0.30 * transmitted) * (1. - edge);
            let front = edge * (0.92 + 0.075 * rim);
            for (c, b) in [(body.b, back.b), (body.g, back.g), (body.r, back.r), (1., 1.)] {
                bgra.push(((front * c + a * b) * 255.).round() as u8);
            }
        }
    }
    Bitmap::new(n, n, bgra)
}

impl Tile {
    pub fn tool(ui: &Ui, tool: Tool, size: f32) -> Self {
        Self { plate: ui.st.jelly.cached("tool", None, Some(tool.tint()), ui.c.dark, size, ui.p.scale), mark: Mark::Tool(tool), badge: None }
    }
    pub fn app(ui: &Ui, key: &str, name: &str, size: f32, badge: Option<String>) -> Self {
        let image = ui.st.icon(key);
        let plate = ui.st.jelly.cached(key, image.as_ref(), None, ui.c.dark, size, ui.p.scale);
        let mark = match image {
            Some(b) => Mark::Image(b.clone(), opaque_corners(&b)),
            None => Mark::Initial(name.chars().take(1).collect()),
        };
        Self { plate, mark, badge }
    }

    pub fn draw(&self, p: &Painter, area: Rect, hot: bool) {
        p.image_fit(&self.plate, area, 1.);
        let r = area.inset(5., 5.);
        let a = r.center(r.w * 0.66, r.h * 0.66);
        p.fill_gradient(a.offset(0., 1.1), a.w * 0.32, &[(0., Color::BLACK.alpha(0.)), (1., Color::BLACK.alpha(0.16))], false);
        match &self.mark {
            Mark::Image(b, true) => p.image(b, a, a.w * 0.23, 1.),
            Mark::Image(b, false) => p.image_fit(b, a, 1.),
            Mark::Initial(s) => p.text(s, a, Ui::style(a.h * 0.77, 700, Color::WHITE, Align::Center)),
            Mark::Tool(t) => symbol(p, a, *t),
        }
        let glass = r.inset(1.5, 1.5).cut_top(r.h * 0.41);
        p.fill_gradient(glass, glass.h * 0.5, &[(0., Color::WHITE.alpha(if hot { 0.48 } else { 0.16 })), (1., Color::WHITE.alpha(0.))], false);
        if hot {
            p.fill_gradient(r.inset(3., 1.).cut_bottom(r.h * 0.17), 3., &[(0., Color::WHITE.alpha(0.)), (1., Color::WHITE.alpha(0.46))], false);
        }
        if let Some(value) = &self.badge {
            let (w, h) = match value.len() {
                0 => (10., 10.),
                1 => (16., 16.),
                2 => (20., 16.),
                _ => (26., 16.),
            };
            let badge = rect(area.x + 0.6, area.y + 0.6, w, h);
            p.fill(badge.offset(0., 0.8), h / 2., Color::BLACK.alpha(0.35));
            p.fill_gradient(badge, h / 2., &[(0., rgb(0xff99a0)), (0.38, rgb(0xfa2446)), (0.82, rgb(0xc40834)), (1., rgb(0xff6974))], false);
            p.stroke(badge, h / 2., 0.8, Color::WHITE.alpha(0.80));
            p.text(value, badge, Ui::style(10., 700, Color::WHITE, Align::Center));
        }
    }
}

fn symbol(p: &Painter, a: Rect, tool: Tool) {
    let k = a.w / 20.;
    let tile = |x: f32, y: f32, w: f32, h: f32| rect(a.x + x * k, a.y + y * k, w * k, h * k);
    let ivory = Color::WHITE;
    let raised = |r: Rect, q: f32, base: Color| {
        p.fill(r.offset(0., k), q * k, Color::BLACK.alpha(0.16));
        p.fill_gradient(r, q * k, &[(0., ivory), (1., base)], false);
    };
    match tool {
        Tool::Drawer => {
            for i in 0..9 {
                raised(tile(1. + (i % 3) as f32 * 6.4, 1. + (i / 3) as f32 * 6.4, 4.9, 4.9), 1.65, rgb(0xddd9ff));
            }
        }
        Tool::Layout(_) => {
            for r in [tile(0., 2., 8., 16.), tile(10., 2., 10., 7.), tile(10., 11., 10., 7.)] {
                raised(r, 2., rgb(0xc5edff));
            }
        }
        Tool::Search => {
            let lens = tile(0.7, 0.7, 13.6, 13.6);
            p.fill(lens, 7. * k, rgb(0x0362a2).alpha(0.54));
            p.stroke(lens, 7. * k, 2.4 * k, ivory);
            p.circle(lens.cx() - 2. * k, lens.cy() - 2. * k, 1.35 * k, ivory.alpha(0.68));
            p.line(tile(13., 13., 0., 0.).center_point(), tile(18., 18., 0., 0.).center_point(), 3.2 * k, ivory);
            p.circle(a.x + 18. * k, a.y + 18. * k, 1.6 * k, ivory);
        }
        Tool::Files => {
            p.fill(tile(0., 2., 9., 6.), 1.8 * k, rgb(0xfff3b5));
            p.fill(tile(0., 4., 20., 13.), 2. * k, rgb(0xda7512));
            raised(tile(1.5, 5., 17., 8.), 1., rgb(0xfff9e9));
            raised(tile(0., 7., 20., 11.), 2.1, rgb(0xffcf56));
        }
        Tool::Bin(full) => {
            raised(tile(3., 6., 14., 13.), 2.8, rgb(0xcde9ff));
            if full {
                p.fill(tile(5., 1., 8., 6.), 1., rgb(0xffcb60));
                p.fill(tile(10., 2., 6., 5.), 1., ivory);
            } else {
                p.stroke(tile(7., 0., 6., 5.), 1.6 * k, 1.6 * k, ivory);
            }
            raised(tile(1., if full { 5. } else { 3. }, 18., 2.5), 1.25, ivory);
            for x in [6., 9.3, 12.6] {
                p.fill(tile(x, 8.5, 1.5, 7.5), k, tool.tint());
            }
        }
    }
}

// Small controls keep their native text and glyphs above the translucent lens.
pub fn micro(p: &Painter, c: Palette, r: Rect) {
    let q = r.h * 0.42;
    let base = c.accent.mix(if c.dark { rgb(0x6984ab) } else { rgb(0xb9d6fa) }, 0.78);
    p.fill(r.offset(0., 0.9), q, Color::BLACK.alpha(0.13));
    p.fill_gradient(r, q, &[(0., base.mix(Color::WHITE, 0.62).alpha(0.62)), (0.42, base.alpha(0.33)), (0.86, base.alpha(0.52)), (1., base.mix(Color::WHITE, 0.42).alpha(0.65))], false);
    p.stroke(r, q, 0.8, Color::WHITE.alpha(0.36));
    p.fill_gradient(r.inset(2., 1.).cut_top(r.h * 0.37), q * 0.6, &[(0., Color::WHITE.alpha(0.27)), (1., Color::WHITE.alpha(0.))], false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_or_chromatic_pixels() {
        let solid = |v| Bitmap::new(2, 2, [v, v, v, 255].repeat(4));
        assert!(dominant(&solid(0)).luminance() < 0.12);
        assert!(dominant(&solid(255)).luminance() > 0.48);
        assert!(opaque_corners(&solid(128)));
        let image = Bitmap::new(2, 2, vec![0, 0, 0, 0, 0, 128, 0, 128, 0, 240, 0, 255, 255, 255, 255, 255]);
        assert!(!opaque_corners(&image));
        let (h, s, l) = dominant(&image).hsl();
        assert!((h - 120.).abs() < 0.1 && s < 0.81 && (0.47..0.66).contains(&l));
    }

    #[test]
    fn cache_tracks_replacement_theme_and_dpi() {
        let image = Bitmap::new(1, 1, vec![255; 4]);
        let cache = Cache::default();
        let get = |b, dark, k| cache.cached("browser", Some(b), None, dark, 34., k);
        let first = get(&image, true, 1.);
        assert!(Rc::ptr_eq(&first, &get(&image, true, 1.)));
        assert!(!Rc::ptr_eq(&first, &get(&image, false, 1.)));
        let replacement = Bitmap::new(1, 1, vec![255; 4]);
        assert!(!Rc::ptr_eq(&first, &get(&replacement, true, 1.)));
        for scale in [1., 1.25, 1.5, 2., 2.5, 3.] {
            let b = get(&image, true, scale);
            assert_eq!(b.w, (88. * scale) as u32);
            assert_eq!(b.bgra[3], 0);
            assert!(b.bgra.chunks_exact(4).all(|p| p[..3].iter().all(|v| *v <= p[3])));
        }
    }
}
