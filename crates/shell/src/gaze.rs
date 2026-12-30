//! All layers sample the same live composition surface. Masks are built once in
//! source coordinates, so the desktop's centre crop applies equally to video and stills.
use smooth_compose::{Bitmap, Gfx};
use smooth_core::config::MaterialTheme as Theme;
use smooth_platform::util::Monitor;
use std::{path::Path, rc::Rc, time::Instant};
use windows::{core::Result, UI::Composition::*};
use windows_numerics::{Matrix4x4 as Mat, Vector3};

type Point = [f32; 2];
#[derive(Clone, Copy, serde::Deserialize, Debug, PartialEq)]
pub struct Marks {
    #[serde(alias = "face_center")]
    face: Point,
    nose: Point,
    chin: Point,
    left_eye: Point,
    right_eye: Point,
}
impl Marks {
    pub(crate) fn parse(json: &serde_json::Value, key: &str) -> Option<Self> {
        serde_json::from_value::<Self>(json.get(key)?.clone()).ok().filter(Self::valid)
    }
    pub fn load(theme: Theme, enabled: bool, path: &Path) -> Option<Self> {
        if !enabled {
            return None;
        }
        let (key, defaults) = match theme {
            Theme::MatteObsidian => return None,
            Theme::PorcelainWhite => ("whitegold", Self { face: [0.5000, 0.4550], nose: [0.5000, 0.5500], chin: [0.5000, 0.6160], left_eye: [0.4355, 0.3830], right_eye: [0.5645, 0.3830] }),
            Theme::TranslucentFrost => ("shadow", Self { face: [0.5000, 0.4550], nose: [0.5000, 0.5500], chin: [0.5000, 0.6160], left_eye: [0.4355, 0.3830], right_eye: [0.5640, 0.3830] }),
        };
        let sidecar = path.with_file_name("wallpaper-landmarks.json");
        let custom = sidecar
            .metadata()
            .ok()
            .filter(|f| f.is_file() && f.len() <= 65536)
            .and_then(|_| std::fs::read(sidecar).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|json| {
                let exact = path.file_stem()?.to_str()?.to_ascii_lowercase();
                if exact.starts_with(&format!("{key}_")) {
                    if let Some(marks) = Self::parse(&json, &exact) {
                        return Some(marks);
                    }
                }
                Self::parse(&json, key)
            });
        Some(custom.unwrap_or(defaults))
    }
    fn valid(&self) -> bool {
        [self.face, self.nose, self.chin, self.left_eye, self.right_eye].into_iter().flatten().all(|x| (0.04..=0.96).contains(&x))
            && self.left_eye[0] < self.nose[0]
            && self.right_eye[0] > self.nose[0]
            && self.left_eye[1].max(self.right_eye[1]) < self.nose[1]
            && self.nose[1] < self.chin[1]
    }
    fn weight(&self, p: Point, index: usize) -> f32 {
        let gaussian = |center: Point, rx: f32, ry: f32| {
            let r = ((p[0] - center[0]) / rx).powi(2) + ((p[1] - center[1]) / ry).powi(2);
            if r >= 1. {
                0.
            } else {
                ((-3.5 * r).exp() - 0.03019738) / 0.9698026
            }
        };
        match index {
            0 => (gaussian(self.face, 0.185, 0.36) * 2.2).min(1.),
            1 => gaussian(self.nose, 0.072, 0.127).max(gaussian(self.chin, 0.086, 0.14)),
            _ => (gaussian(self.left_eye, 0.017, 0.015).max(gaussian(self.right_eye, 0.017, 0.015)) * 1.65).min(1.),
        }
    }
}

fn axis(value: f32) -> f32 {
    value.signum() * ((value.abs() - 0.06) / 0.94).clamp(0., 1.)
}
#[derive(Default)]
struct Spring {
    pos: Point,
    velocity: Point,
}
impl Spring {
    fn step(&mut self, target: Point, dt: f32) -> bool {
        let mut moving = false;
        let h = dt.clamp(0., 0.05);
        // Exact solution of x'' + 2ωx' + ω²(x - target) = 0.
        let omega = 2.72;
        let decay = (-omega * h).exp();
        for (k, t) in target.into_iter().enumerate() {
            let t = t.clamp(-1., 1.);
            let x = self.pos[k] - t;
            let v = self.velocity[k];
            let b = v + omega * x;
            self.velocity[k] = ((v - omega * b * h) * decay).clamp(-1.05, 1.05);
            self.pos[k] = (t + (x + b * h) * decay).clamp(self.pos[k] - 1.05 * h, self.pos[k] + 1.05 * h).clamp(-1., 1.);
            if (self.pos[k] - t).abs() < 0.0005 && self.velocity[k].abs() < 0.001 {
                self.pos[k] = t;
                self.velocity[k] = 0.;
            } else {
                moving = true;
            }
        }
        moving
    }
}
pub struct Rig {
    base: SpriteVisual,
    head: ContainerVisual,
    muzzle: SpriteVisual,
    eyes: SpriteVisual,
    span: Point,
    center: Point,
    spring: Spring,
    last: Option<Instant>,
    fixed_frame: bool,
}
impl Rig {
    pub fn build(gfx: &Rc<Gfx>, base: &SpriteVisual, source: &CompositionSurfaceBrush, marks: Marks, aspect: f32) -> Result<Self> {
        let c = &gfx.compositor;
        let size = base.Size()?;
        let span = [size.X.max(size.Y * aspect), size.Y.max(size.X / aspect)];
        let center = [size.X * 0.5 + (marks.face[0] - 0.5) * span[0], size.Y * 0.5 + (marks.face[1] - 0.5) * span[1]];
        let head = c.CreateContainerVisual()?;
        head.SetSize(size)?;
        let layer = |index: usize| -> Result<SpriteVisual> {
            let w = if index == 2 { 1024 } else { 384 };
            let h = ((w as f32 / aspect).round() as u32).clamp(64, 2048);
            let mut alpha = Vec::with_capacity((w * h * 4) as usize);
            for j in 0..h {
                for i in 0..w {
                    let a = marks.weight([(i as f32 + 0.5) / w as f32, (j as f32 + 0.5) / h as f32], index);
                    alpha.extend([(a * 255.).round() as u8; 4]);
                }
            }
            let mask = gfx.layer()?;
            let b = Bitmap::new(w, h, alpha);
            mask.paint(w as f32, h as f32, 1., |p| p.image(&b, p.area(), 0., 1.))?;
            mask.brush().SetStretch(CompositionStretch::UniformToFill)?;
            mask.brush().SetHorizontalAlignmentRatio(0.5)?;
            mask.brush().SetVerticalAlignmentRatio(0.5)?;
            let brush = c.CreateMaskBrush()?;
            brush.SetSource(source)?;
            brush.SetMask(mask.brush())?;
            let v = c.CreateSpriteVisual()?;
            v.SetSize(size)?;
            v.SetBrush(&brush)?;
            head.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        layer(0)?;
        let muzzle = layer(1)?;
        let eyes = layer(2)?;
        // Overscan the common parent to leave a guard band for reverse parallax.
        base.SetCenterPoint(Vector3 { X: size.X / 2., Y: size.Y / 2., Z: 0. })?;
        base.SetScale(Vector3 { X: 1.004, Y: 1.004, Z: 1. })?;
        base.Children()?.InsertAtTop(&head)?;
        Ok(Self { base: base.clone(), head, muzzle, eyes, span, center, spring: Spring::default(), last: None, fixed_frame: false })
    }
    pub fn fit_exactly(&mut self) -> Result<()> {
        self.fixed_frame = true;
        self.base.SetScale(Vector3 { X: 1., Y: 1., Z: 1. })
    }
    pub fn pause(&mut self) {
        self.last = None;
    }
    pub fn frame(&mut self, m: &Monitor, (x, y): (i32, i32), now: Instant) -> Result<bool> {
        let target = [axis(2. * (x - m.x) as f32 / m.w as f32 - 1.), axis(2. * (y - m.y) as f32 / m.h as f32 - 1.)];
        if self.last.is_none() && self.spring.pos == target {
            return Ok(false);
        }
        let dt = self.last.replace(now).map_or(1. / 60., |t| now.duration_since(t).as_secs_f32());
        let moving = self.spring.step(target, dt);
        if !moving {
            self.last = None;
        }
        let [x, y] = self.spring.pos;
        let [w, h] = self.span;
        let [cx, cy] = self.center;
        let (sin, cos) = (-1.8 * y).to_radians().sin_cos();
        let pitch = Mat { M22: cos, M23: sin, M32: -sin, M33: cos, ..Mat::translation(0., 0., 0.) };
        let bg = if self.fixed_frame { Vector3::default() } else { Vector3 { X: -0.00055 * m.w as f32 * x, Y: -0.00055 * m.h as f32 * y, Z: 0. } };
        self.base.SetOffset(bg)?;
        self.head.SetTransformMatrix(
            Mat::translation(-cx, -cy, 0.) * Mat::rotation_y(3. * x) * pitch * Mat::perspective_projection(w * 2.5) * Mat::translation(cx + x * w * 0.00135 - bg.X, cy + y * h * 0.0014 - bg.Y, 0.),
        )?;
        self.muzzle.SetOffset(Vector3 { X: x * w * 0.0009, Y: y * h * 0.001, Z: 0. })?;
        self.eyes.SetOffset(Vector3 { X: x * w * 0.0013, Y: y * h * 0.00095, Z: 0. })?;
        Ok(moving)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Ok(children) = self.base.Children() {
            let _ = children.Remove(&self.head);
        }
        let _ = self.base.SetOffset(Vector3::default());
        let _ = self.base.SetScale(Vector3 { X: 1., Y: 1., Z: 1. });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidecar_only_overrides_its_slot() {
        let dir = std::env::temp_dir().join(format!("carey-gaze-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("wallpaper-landmarks.json");
        let image = dir.join("whitegold.mp4");
        let shadow = Marks::load(Theme::TranslucentFrost, true, &image);
        std::fs::write(&file, br#"{"whitegold":{"face":[0.51,0.5],"nose":[0.51,0.55],"chin":[0.51,0.64],"left_eye":[0.45,0.43],"right_eye":[0.57,0.43]},"shadow":{}}"#).unwrap();
        assert_eq!(Marks::load(Theme::PorcelainWhite, true, &image).unwrap().chin, [0.51, 0.64]);
        assert_eq!(Marks::load(Theme::TranslucentFrost, true, &image), shadow);
        assert_eq!(Marks::load(Theme::MatteObsidian, true, &image), None);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn exact_ratio_then_legacy_even_on_invalid_coordinates() {
        let root = std::env::temp_dir().join(format!("carey-gaze-ratio-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("whitegold_32x9.png");
        let file = root.join("wallpaper-landmarks.json");
        let legacy = serde_json::json!({"face_center":[0.52,0.5],"nose":[0.51,0.55],"chin":[0.51,0.64],"left_eye":[0.45,0.43],"right_eye":[0.57,0.43]});
        let mut json = serde_json::json!({"whitegold":legacy,"whitegold_32x9":legacy});
        for (x, want) in [(0.49, 0.49), (-1., 0.52)] {
            json["whitegold_32x9"]["face_center"][0] = x.into();
            std::fs::write(&file, json.to_string()).unwrap();
            assert_eq!(Marks::load(Theme::PorcelainWhite, true, &path).unwrap().face[0], want);
            assert_eq!(Marks::load(Theme::PorcelainWhite, true, &root.join("whitegold_4x3.mp4")).unwrap().face[0], 0.52);
            assert_eq!(Marks::load(Theme::PorcelainWhite, false, &path), None);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn heavy_critical_response() {
        let mut s = Spring::default();
        for i in 1..=300 {
            let prev = s.pos;
            let active = s.step([2., -5.], 1. / 60.);
            if i == 6 {
                assert!(s.pos[0] > 0. && s.pos[0] < 0.04);
            }
            if i == 150 {
                assert!((0.985..0.999).contains(&s.pos[0]));
            }
            assert!((prev[0]..=1.).contains(&s.pos[0]) && (-1.0..=prev[1]).contains(&s.pos[1]));
            if i == 300 {
                assert!(!active);
            }
        }
        for _ in 0..180 {
            let old = s.pos[0];
            s.step([-1., 1.], 1. / 60.);
            assert!((s.pos[0] - old).abs() <= 1.051 / 60.);
        }
        assert_eq!([axis(-9.), axis(-0.06), axis(0.04), axis(9.)], [-1., 0., 0., 1.]);
    }
    #[test]
    fn scope_and_eye_windows() {
        for &m in Theme::ALL {
            let path = Path::new("placeholder.jpg");
            assert!(Marks::load(m, false, path).is_none());
            let marks = Marks::load(m, true, path);
            assert_eq!(marks.is_some(), m != Theme::MatteObsidian);
            if let Some(mark) = marks {
                assert!(mark.valid());
                assert_eq!(mark.weight(mark.left_eye, 2), 1.);
                assert_eq!(mark.weight(mark.right_eye, 2), 1.);
                assert_eq!(mark.weight(mark.chin, 2), 0.);
                assert_eq!(mark.weight([0., 0.], 0), 0.);
                assert!(!Marks { nose: [1., 0.], ..mark }.valid());
            }
        }
    }
}
