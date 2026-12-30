//! Orthographic miniature rasterizer. World space is [-1,1], +Y down, +Z toward the eye.
//! Curves share the depth buffer with planar facets, including at self intersections.
use smooth_core::color::{rgb, Color};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sculpture {
    OrbitRingPearl,
    CubeMatrix3x3,
    StackedGlassDiscs,
    FacetedOctahedronGold,
    CloudOrbit,
    LiquidMercuryBlobs,
    NewtonsCradle,
    InfinityTrackBeads,
    LavenderTrefoilKnot,
}

#[derive(Clone, Copy)]
struct V(f32, f32, f32);
impl V {
    fn minus(self, b: V) -> V {
        V(self.0 - b.0, self.1 - b.1, self.2 - b.2)
    }
    fn dot(self, b: V) -> f32 {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }
    fn scaled(self, s: f32) -> V {
        V(self.0 * s, self.1 * s, self.2 * s)
    }
    fn unit(self) -> V {
        self.scaled(self.dot(self).max(1e-9).sqrt().recip())
    }
    fn rotate(self, a: f32) -> V {
        let (s, c) = a.sin_cos();
        V(c * self.0 - s * self.1, s * self.0 + c * self.1, self.2)
    }
}

const GOLD: Color = rgb(0xe8b765);
const SILVER: Color = rgb(0xb1c5e3);
const DARK: Color = rgb(0x30384b);
const PEARL: Color = rgb(0xf9faff);

fn lit(n: V, base: Color) -> Color {
    let diffuse = n.dot(V(-0.46, -0.76, 0.46)).max(0.);
    let spec = n.dot(V(-0.265, -0.444, 0.856)).max(0.);
    let spec4 = spec.powi(4);
    let spec36 = spec4.powi(8) * spec4;
    let edge = (1. - n.2.abs()).max(0.).powi(3);
    let c = rgb(0x090c19).mix(base, 0.31 + 0.69 * diffuse);
    let reflection = (0.95 * spec36 + 0.28 * spec4 * spec + 0.63 * edge + 0.19 * (n.1 * 5.).sin().max(0.)).min(1.);
    c.mix(PEARL, reflection)
}

fn chrome(n: V) -> Color {
    // A broad overhead softbox, a dark horizon and a thin reflected crescent.
    let h = n.1 + 0.16 * n.0 + 0.28 * (1. - n.2);
    let sky = rgb(0x394665).mix(PEARL, (-h * 1.22 + 0.35).clamp(0., 0.92) * (0.52 + 0.48 * n.2));
    let ground = rgb(0x0e142a).mix(SILVER, ((h - 0.1) * 1.55).clamp(0., 1.));
    let c = sky.mix(ground, ((h + 0.06) * 13.).clamp(0., 1.));
    let arc = (1. - (n.2 - 0.55).abs() * 8.).max(0.) * (-n.1 - n.0 * 0.4).clamp(0., 1.);
    c.mix(Color::WHITE, (arc + (0.33 - n.2).max(0.) * 2. + n.dot(V(-0.32, -0.48, 0.817)).max(0.).powi(45)).min(1.))
}

struct Raster {
    n: usize,
    depth: Vec<f32>,
    color: Vec<Color>,
}
impl Raster {
    fn new(n: usize) -> Self {
        Self { n, depth: vec![f32::NEG_INFINITY; n * n], color: vec![Color::BLACK.alpha(0.); n * n] }
    }
    fn scan(&mut self, x: (f32, f32), y: (f32, f32), mut sample: impl FnMut(f32, f32, f32) -> Option<(f32, Color)>) {
        let k = self.n as f32 * 0.5;
        let bounds = |(l, h): (f32, f32)| ((l + 1.) * k) as usize..(((h + 1.) * k).ceil() as usize).min(self.n);
        for j in bounds(y) {
            let v = (j as f32 + 0.5) / k - 1.;
            for i in bounds(x) {
                let u = (i as f32 + 0.5) / k - 1.;
                let idx = j * self.n + i;
                if let Some((z, c)) = sample(u, v, self.depth[idx]) {
                    if z > self.depth[idx] {
                        self.depth[idx] = z;
                        let old = self.color[idx];
                        self.color[idx] = if c.a >= 1. || old.a == 0. {
                            c
                        } else {
                            let a = c.a + old.a * (1. - c.a);
                            old.mix(c, c.a / a).alpha(a)
                        };
                    }
                }
            }
        }
    }
    fn tube(&mut self, a: V, b: V, r: f32, c: Color) {
        let d = b.minus(a);
        let xy2 = (d.0 * d.0 + d.1 * d.1).max(1e-10);
        let inv = xy2.recip();
        let slope = d.2 * (inv / (xy2 + d.2 * d.2)).sqrt();
        self.scan((a.0.min(b.0) - r, a.0.max(b.0) + r), (a.1.min(b.1) - r, a.1.max(b.1) + r), |x, y, depth| {
            // Maximise the near intersection along the 3D segment. The nearest
            // projected point alone gives visible seams on tilted curves.
            let t0 = ((x - a.0) * d.0 + (y - a.1) * d.1) * inv;
            let perpendicular = (x - a.0) * d.1 - (y - a.1) * d.0;
            let span = r * r - perpendicular * perpendicular * inv;
            if span < 0. {
                return None;
            }
            let t = (t0 + slope * span.sqrt()).clamp(0., 1.);
            let (u, v) = (x - a.0 - d.0 * t, y - a.1 - d.1 * t);
            let q = r * r - u * u - v * v;
            if q < 0. {
                return None;
            }
            let w = q.sqrt();
            let z = a.2 + d.2 * t + w;
            // Adjacent capsules overlap strongly. Shade only visible samples.
            if z <= depth {
                return None;
            }
            let n = V(u, v, w).scaled(1. / r);
            let shade = if c == SILVER && r > 0.08 { chrome(n) } else { lit(n, c) };
            Some((z, shade))
        });
    }
    fn curve(&mut self, r: f32, c: Color, path: impl Fn(f32) -> V) {
        let count = (self.n / 2).clamp(80, 256);
        let mut prev = path(0.);
        for i in 1..=count {
            let next = path(TAU * i as f32 / count as f32);
            self.tube(prev, next, r, c);
            prev = next;
        }
    }
    fn triangle(&mut self, a: V, b: V, c: V, base: Color) {
        let (u, v) = (b.minus(a), c.minus(a));
        let cross = V(u.1 * v.2 - u.2 * v.1, u.2 * v.0 - u.0 * v.2, u.0 * v.1 - u.1 * v.0);
        if cross.2.abs() < 1e-6 {
            return;
        }
        let n = cross.unit().scaled(cross.2.signum());
        let shade = lit(n, base);
        self.scan((a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0)), (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1)), |x, y, _| {
            let s = ((x - a.0) * v.1 - (y - a.1) * v.0) / cross.2;
            let t = (u.0 * (y - a.1) - u.1 * (x - a.0)) / cross.2;
            if s.min(t) < -1e-5 || s + t > 1.00001 {
                return None;
            }
            Some((a.2 + s * u.2 + t * v.2, shade.mix(PEARL, 0.12 * s + 0.04 * t)))
        });
    }
    fn cube(&mut self, x: f32, y: f32, z: f32) {
        let top = V(x, y - 0.19, z);
        let left = V(x - 0.15, y - 0.11, z + 0.1);
        let right = V(x + 0.15, y - 0.11, z + 0.1);
        let front = V(x, y - 0.03, z + 0.2);
        let down = |p: V| V(p.0, p.1 + 0.21, p.2 - 0.09);
        for (a, b, c, d, base) in [(top, left, front, right, PEARL), (left, down(left), down(front), front, rgb(0x9bc5fd)), (right, front, down(front), down(right), rgb(0x6287cf))] {
            self.triangle(a, b, c, base);
            self.triangle(a, c, d, base);
            for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
                self.tube(p, q, 0.009, SILVER);
            }
        }
    }
    fn mercury(&mut self, t: f32, full: bool) {
        // Smooth union of the spheres' squared height fields. Differentiate the
        // blended surface, so the reflections flow across the neck as it forms.
        let field = |x: f32, y: f32| {
            let sphere = |cx: f32, cy: f32, r: f32| r * r - (x - cx).powi(2) - (y - cy).powi(2);
            let union = |a: f32, b: f32| a.max(b) + (0.15 - (a - b).abs()).max(0.).powi(2) / 0.6;
            if !full {
                return sphere(0.035 * t.sin(), -0.03 * t.cos(), 0.53);
            }
            let a = sphere(-0.17, 0.09, 0.445);
            let b = sphere(0.38 + 0.14 * t.sin(), -0.27 + 0.18 * t.cos(), 0.335);
            let c = sphere(0.33 - 0.16 * t.cos(), 0.41 + 0.13 * t.sin(), 0.236);
            union(union(a, b), c)
        };
        self.scan((-1., 1.), (-1., 1.), |x, y, _| {
            let q = field(x, y);
            if q < 0. {
                return None;
            }
            let z = q.sqrt();
            let n = V(field(x - 0.002, y) - field(x + 0.002, y), field(x, y - 0.002) - field(x, y + 0.002), 0.008 * z).unit();
            Some((z, chrome(n)))
        })
    }
    fn scene(&mut self, kind: Sculpture, t: f32, full: bool) {
        use Sculpture::*;
        match kind {
            OrbitRingPearl => {
                let path = |a: f32| V(0.625 * a.cos(), 0.58 * a.sin(), 0.23 * a.sin()).rotate(-0.31);
                self.curve(0.128, DARK, path);
                let mut p = path(t - 0.52);
                p.2 += 0.16;
                self.tube(p, p, 0.221, PEARL);
            }
            CubeMatrix3x3 => {
                for i in -1..=1 {
                    for j in -1..=1 {
                        let d = (i + j) as f32;
                        self.cube((i - j) as f32 * 0.184, d * 0.219 + 0.096 * (t - d * 1.13).sin(), d * 0.46);
                    }
                }
            }
            StackedGlassDiscs => {
                for i in 0..3 {
                    let y = (1. - i as f32) * 0.32 + 0.078 * (t - i as f32 * 0.92).sin();
                    let z = i as f32 * 2.;
                    self.scan((-0.69, 0.69), (y - 0.25, y + 0.33), |x, v, _| {
                        let q = (x / 0.68).powi(2);
                        if q > 1. {
                            return None;
                        }
                        let h = 0.235 * (1. - q).sqrt();
                        let dy = v - y;
                        if dy < -h || dy > h + 0.092 {
                            return None;
                        }
                        let c = if dy > h {
                            rgb(0x2452b6).mix(rgb(0x86ecff), (0.5 + 0.5 * (9. * x).cos()) * 0.85)
                        } else {
                            rgb(0x407cee).mix(PEARL, (0.52 - 0.42 * x - 1.12 * dy).clamp(0., 1.)).alpha(0.76)
                        };
                        Some((z + dy, c))
                    });
                    self.curve(0.024, rgb(0x83caff), |a| V(0.68 * a.cos(), y + 0.235 * a.sin(), z + 0.4));
                    self.curve(0.008, PEARL, |a| V(0.65 * a.cos(), y + 0.214 * a.sin(), z + 0.5));
                }
            }
            FacetedOctahedronGold => {
                let vertex = |i: f32| {
                    let (s, c) = (t + i * TAU / 4. + 0.43).sin_cos();
                    V(0.57 * c, 0.14 * s, 0.57 * s).rotate(0.16)
                };
                for i in 0..4 {
                    let (a, b) = (vertex(i as f32), vertex(i as f32 + 1.));
                    for sign in [-1., 1.] {
                        let pole = V(0., 0.77 * sign, -0.19 * sign).rotate(0.16);
                        self.triangle(pole, a, b, DARK);
                        self.tube(pole, a, 0.014, GOLD);
                    }
                    self.tube(a, b, 0.014, GOLD);
                }
                self.curve(0.044, GOLD, |a| V(0.855 * a.cos(), 0.247 * a.sin(), 0.81 * a.sin()).rotate(-0.4 + 0.15 * t.sin()));
            }
            CloudOrbit => {
                // A floating porcelain cloud above two polished sync tracks.
                let y = -0.07 - 0.055 * t.sin();
                for (x, dy, z, r, color) in [
                    (-0.42, 0., 0., 0.31, 0x87c8ff),
                    (0.39, -0.02, 0.04, 0.34, 0x65a4ef),
                    (-0.06, -0.22, 0.01, 0.43, 0xcbeaff),
                ] {
                    let p = V(x, y + dy, z);
                    self.tube(p, p, r, rgb(color));
                }
                self.tube(V(-0.39, y + 0.09, 0.12), V(0.39, y + 0.09, 0.12), 0.23, rgb(0x8ccaff));
                let orbit = |a: f32| V(0.675 * a.cos(), 0.43 + 0.148 * a.sin(), 0.64 * a.sin());
                self.curve(0.101, SILVER, orbit);
                self.curve(0.026, rgb(0x55dcff), |a| V(0.675 * a.cos(), 0.43 + 0.148 * a.sin(), 0.64 * a.sin() + 0.106));
                for a in [t + 0.55, t + 3.69] {
                    let p = orbit(a);
                    self.tube(p, p, 0.119, PEARL);
                }
            }
            LiquidMercuryBlobs => self.mercury(t, full),
            NewtonsCradle => {
                for x in [-0.715, 0.715] {
                    self.tube(V(x, -0.52, -0.4), V(x, 0.54, -0.4), 0.035, SILVER);
                }
                for y in [-0.52, 0.54] {
                    self.tube(V(-0.715, y, -0.4), V(0.715, y, -0.4), 0.04, SILVER);
                }
                // Equal masses exchange velocities at the vertical. Third harmonic
                // is the first finite-amplitude correction to the simple pendulum.
                let theta = 0.52 * t.cos() + 0.52f32.powi(3) * (t.cos() - (3. * t).cos()) / 192.;
                for (i, a) in [theta.min(0.), 0., 0., theta.max(0.)].into_iter().enumerate() {
                    let x = (i as f32 - 1.5) * 0.276;
                    let p = V(x + 0.721 * a.sin(), -0.52 + 0.721 * a.cos(), 0.1);
                    for d in [-0.054, 0.054] {
                        self.tube(V(x + d, -0.52, -0.37), p, 0.012, SILVER);
                    }
                    self.tube(p, p, 0.138, if i == 3 { GOLD } else { SILVER });
                }
            }
            InfinityTrackBeads => {
                let path = |a: f32| V(0.735 * a.cos(), 0.367 * (2. * a).sin(), 0.28 * a.sin()).rotate(-0.18);
                self.curve(0.096, DARK, path);
                for i in 0..4 {
                    let mut p = path(t + i as f32 * TAU / 4. + 0.46);
                    p.2 += 0.113;
                    self.tube(p, p, 0.149, if i == 0 { GOLD } else { PEARL });
                }
            }
            LavenderTrefoilKnot => {
                self.curve(0.147, rgb(0xb190ff), |a| {
                    let v = V(0.228 * (a.sin() + 2. * (2. * a).sin()), 0.228 * (a.cos() - 2. * (2. * a).cos()), -0.31 * (3. * a).sin());
                    V(v.0, v.1 + 0.07 * t.cos() * v.2, v.2).rotate(t)
                });
            }
        }
    }
    // Premultiplied BGRA box resolve. Blur the offset silhouette
    // without projecting it onto the front of the sculpture.
    fn resolve(&self) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(self.n * self.n);
        let size = self.n / 2;
        let offset = (size / 42).max(1);
        let mut shadow = vec![0.; size * size];
        for j in 2 * offset..size {
            for i in offset..size {
                shadow[j * size + i] = self.color[(j - 2 * offset) * 2 * self.n + 2 * (i - offset)].a;
            }
        }
        // Two separable box blurs approximate a soft penumbra. Transpose on
        // each pass so the same sliding window handles both axes.
        let mut scratch = vec![0.; shadow.len()];
        for _ in 0..4 {
            for (y, row) in shadow.chunks_exact(size).enumerate() {
                let mut sum: f32 = row[..offset.min(size)].iter().sum();
                for x in 0..size {
                    if x + offset < size {
                        sum += row[x + offset];
                    }
                    if x > offset {
                        sum -= row[x - offset - 1];
                    }
                    scratch[x * size + y] = sum / (2 * offset + 1) as f32;
                }
            }
            std::mem::swap(&mut shadow, &mut scratch);
        }
        for j in (0..self.n).step_by(2) {
            for i in (0..self.n).step_by(2) {
                let mut sum = [0.; 4];
                for index in [j * self.n + i, j * self.n + i + 1, (j + 1) * self.n + i, (j + 1) * self.n + i + 1] {
                    let c = self.color[index];
                    for (s, v) in sum.iter_mut().zip([c.b, c.g, c.r, 1.]) {
                        *s += v * c.a
                    }
                }
                if sum[3] < 4. {
                    sum[3] += (4. - sum[3]) * shadow[j / 2 * size + i / 2].clamp(0., 1.) * 0.33;
                }
                pixels.extend(sum.map(|v| (v * 63.75 + 0.5) as u8));
            }
        }
        pixels
    }
}

/// Phase is measured in turns. The raster target is capped independently of layout.
pub fn raster(kind: Sculpture, phase: f32, full: bool, size: u32) -> Vec<u8> {
    let mut r = Raster::new(2 * size.clamp(1, 512) as usize);
    r.scene(kind, phase.rem_euclid(1.) * TAU, full);
    r.resolve()
}
