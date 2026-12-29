//! User32 owns each successfully installed cursor. No files or scheme keys are changed.
use smooth_core::config::{CursorMode, MaterialTheme as Theme};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn theme(mode: CursorMode, material: Theme) -> Option<Theme> {
    Some(match mode {
        CursorMode::FollowMaterial => material,
        CursorMode::BlackGold => Theme::MatteObsidian,
        CursorMode::WhiteGold => Theme::PorcelainWhite,
        CursorMode::Frost => Theme::TranslucentFrost,
        CursorMode::Off => return None,
    })
}

pub const ROLES: [SYSTEM_CURSOR_ID; 11] = [OCR_NORMAL, OCR_HAND, OCR_IBEAM, OCR_WAIT, OCR_APPSTARTING, OCR_CROSS, OCR_SIZEALL, OCR_SIZEWE, OCR_SIZENS, OCR_SIZENWSE, OCR_SIZENESW];
type Pt = (f32, f32);
fn segment((x, y): Pt, (a, b): Pt, (c, d): Pt) -> f32 {
    let (u, v) = (c - a, d - b);
    let t = (((x - a) * u + (y - b) * v) / (u * u + v * v)).clamp(0., 1.);
    (x - a - u * t).powi(2) + (y - b - v * t).powi(2)
}
fn polygon(p: Pt, points: &[Pt]) -> f32 {
    let mut inside = false;
    let mut d = 1e4f32;
    let mut a = points[points.len() - 1];
    for &b in points {
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            inside = !inside;
        }
        d = d.min(segment(p, a, b));
        a = b;
    }
    d.sqrt() * if inside { 1. } else { -1. }
}
fn shape(role: SYSTEM_CURSOR_ID, x: f32, y: f32, phase: f32) -> (f32, f32, bool) {
    let (u, v) = (x - 16., y - 16.);
    if role == OCR_WAIT || role == OCR_APPSTARTING && x > 15. && y < 15. {
        let (a, b, r, width) = if role == OCR_WAIT { (u, v, 10., 2.) } else { (x - 23.5, y - 7.5, 5., 1.45) };
        let t = (b.atan2(a) / std::f32::consts::TAU - phase).rem_euclid(1.);
        let radial = (a * a + b * b).sqrt() - r;
        return ((width - radial.abs()).min((t - 0.115).min(1. - t) * r * 4.), radial + 0.45 - (t * 2.).fract(), true);
    }
    let (d, ridge) = match role {
        OCR_NORMAL | OCR_APPSTARTING => {
            let d = polygon((x, y), &[(3., 2.), (25., 17.5), (16., 18.4), (21., 28.), (15.6, 30.5), (10.9, 20.6), (4., 27.)]);
            (d, x - 3. - (y - 2.) * 0.568)
        }
        OCR_HAND => {
            let mut d = polygon((x, y), &[(9.4, 14.), (26.7, 15.), (26., 23.), (23., 29.), (12., 29.), (4., 19.), (6., 16.5), (10., 19.)]);
            for (a, b) in [(12., 4.), (16.5, 10.), (20.8, 11.4), (24.8, 13.5)] {
                d = d.max(2.25 - segment((x, y), (a, b), (a, 19.)).sqrt());
            }
            (d, if y < 16. { (x - 10.).rem_euclid(4.4) - 2.2 } else { x - 17. + (y - 20.) * 0.35 })
        }
        OCR_IBEAM => {
            let bars = 1.35 - segment((u.abs(), v.abs()), (0., 11.), (5., 12.4)).sqrt();
            ((1.55 - u.abs()).min(11.5 - v.abs()).max(bars), u)
        }
        OCR_CROSS => ((1.13 - u.abs().min(v.abs())).min(13. - u.abs().max(v.abs())), if u.abs() < v.abs() { u } else { v }),
        _ => {
            let arrow = |a: f32, b: f32| polygon((a.abs(), b.abs()), &[(-2., -2.), (8., -2.), (8., -6.), (14., 0.), (8., 6.), (8., 2.), (-2., 2.)]);
            let k = std::f32::consts::FRAC_1_SQRT_2;
            match role {
                OCR_SIZEWE => (arrow(u, v), v),
                OCR_SIZENS => (arrow(v, u), u),
                OCR_SIZENWSE => (arrow((u + v) * k, (u - v) * k), (u - v) * k),
                OCR_SIZENESW => (arrow((u - v) * k, (u + v) * k), (u + v) * k),
                _ => (arrow(u, v).max(arrow(v, u)), if u.abs() < v.abs() { u } else { v }),
            }
        }
    };
    (d, ridge, false)
}

pub struct Raster {
    pub hot: (u16, u16),
    pub rgba: Vec<u8>,
}
pub fn raster(m: Theme, role: SYSTEM_CURSOR_ID, n: usize, phase: f32) -> Raster {
    let scale = n as f32 / 32.;
    let hot = match role {
        OCR_NORMAL | OCR_APPSTARTING => (3., 2.),
        OCR_HAND => (12., 2.),
        _ => (16., 16.),
    };
    let hot = ((hot.0 * scale).round() as u16, (hot.1 * scale).round() as u16);
    let mut rgba = Vec::with_capacity(n * n * 4);
    let (dark, light, rim, halo) = match m {
        Theme::MatteObsidian => ([108., 54., 11.], [255., 223., 148.], [251., 254., 255.], [189., 223., 255.]),
        Theme::PorcelainWhite => ([8., 11., 19.], [85., 95., 111.], [233., 188., 110.], [140., 88., 22.]),
        Theme::TranslucentFrost => ([51., 82., 115.], [243., 251., 255.], [192., 242., 255.], [43., 155., 255.]),
    };
    for j in 0..n {
        for i in 0..n {
            let mut sum = [0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (i as f32 + (sx as f32 + 0.5) * 0.25) / scale;
                    let y = (j as f32 + (sy as f32 + 0.5) * 0.25) / scale;
                    let (d, r, ring) = shape(role, x, y, phase);
                    if d < -1.65 {
                        continue;
                    }
                    let edge = 0.32 + 0.52 / scale;
                    let (rgb, alpha) = if d < -0.16 {
                        (halo, 0.53 * ((d + 1.65) / 1.49).powi(3))
                    } else if d < edge {
                        (rim, 1.)
                    } else {
                        let streak = y - x * 0.36;
                        let grain = (streak * 11.3).sin() * 0.034 + (streak * 27.7).sin() * 0.021;
                        let reflection = ((streak * 0.35).cos() * 0.5 + 0.5).powi(3);
                        let t = if r < 0. { 0.67 + 0.26 * reflection - 0.026 * r.abs() } else { 0.08 + 0.48 * reflection + 0.031 * r.abs() };
                        let bevel = ((edge + 0.6 - d) / 0.6).clamp(0., 1.);
                        let spec = (1. - r.abs() / 0.38).max(0.).max(bevel * 0.48);
                        let (a, b) = if ring { ([158., 89., 18.], [255., 232., 156.]) } else { (dark, light) };
                        (std::array::from_fn(|k| (a[k] + (b[k] - a[k]) * (t + grain).clamp(0., 1.)) * (1. - spec) + 255. * spec), 1.)
                    };
                    for k in 0..3 {
                        sum[k] += rgb[k] * alpha;
                    }
                    sum[3] += alpha;
                }
            }
            for c in &sum[..3] {
                rgba.push((c / sum[3].max(0.001)).round() as u8);
            }
            rgba.push((sum[3] * 255. / 16.).round() as u8);
        }
    }
    Raster { hot, rgba }
}

// DIB resource in cursor format. The AND plane follows the bottom-up colour plane.
fn frame(m: Theme, id: SYSTEM_CURSOR_ID, n: usize, phase: f32) -> Vec<u8> {
    let Raster { hot, rgba } = raster(m, id, n, phase);
    let mut data = Vec::new();
    for v in [hot.0, hot.1] {
        data.extend(v.to_le_bytes());
    }
    for v in [40, n as u32, 2 * n as u32, 0x00200001, 0, 0, 0, 0, 0, 0] {
        data.extend(v.to_le_bytes());
    }
    let mut mask = vec![0; n.div_ceil(32) * 4 * n];
    for (y, row) in rgba.chunks_exact(n * 4).rev().enumerate() {
        for (x, p) in row.chunks_exact(4).enumerate() {
            data.extend([p[2], p[1], p[0], p[3]]);
            if p[3] == 0 {
                mask[y * n.div_ceil(32) * 4 + x / 8] |= 128 >> (x % 8);
            }
        }
    }
    data.extend(mask);
    data
}
fn chunk(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(payload);
    if payload.len() % 2 != 0 {
        out.push(0);
    }
    out
}
fn resource(m: Theme, id: SYSTEM_CURSOR_ID, n: usize) -> Vec<u8> {
    if !matches!(id, OCR_WAIT | OCR_APPSTARTING) {
        return frame(m, id, n, 0.);
    }
    // Native ANI scheduling runs only while the busy cursor is displayed.
    let mut ani = b"ACON".to_vec();
    let header = [36u32, 12, 12, 0, 0, 0, 0, 4, 1].map(u32::to_le_bytes).concat();
    ani.extend(chunk(b"anih", &header));
    let mut frames = b"fram".to_vec();
    for index in 0..12 {
        let data = frame(m, id, n, index as f32 / 12.);
        let mut cur = vec![0, 0, 2, 0, 1, 0, n as u8, n as u8, 0, 0];
        cur.extend(&data[..4]);
        cur.extend(((data.len() - 4) as u32).to_le_bytes());
        cur.extend(22u32.to_le_bytes());
        cur.extend(&data[4..]);
        frames.extend(chunk(b"icon", &cur));
    }
    ani.extend(chunk(b"LIST", &frames));
    chunk(b"RIFF", &ani)
}
fn native(data: &[u8], n: usize) -> windows::core::Result<HCURSOR> {
    unsafe { CreateIconFromResourceEx(data, false, 0x30000, n as i32, n as i32, LR_DEFAULTCOLOR).map(|h| HCURSOR(h.0)) }
}
pub fn restore() -> bool {
    (0..3).any(|_| unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default()).is_ok() })
}

#[derive(Default)]
struct Applied {
    current: Option<(Theme, usize)>,
    dirty: bool,
}
impl Applied {
    fn change(&mut self, next: Option<(Theme, usize)>, install: impl FnOnce() -> bool, reset: impl FnOnce() -> bool) {
        if next == self.current && !self.dirty {
            return;
        }
        self.dirty = true;
        self.current = None;
        if next.is_some() && install() {
            self.current = next;
            self.dirty = false;
        } else {
            self.dirty = !reset();
        }
    }
}
type Key = (Theme, usize);
type Resources = Vec<Vec<u8>>;

#[derive(Default)]
pub struct Suite {
    state: Applied,
    pending: Option<(Key, std::sync::mpsc::Receiver<Resources>)>,
    // Keep only the current theme's four DPI variants, never live HCURSORs.
    cache: Vec<(Key, Resources)>,
}
impl Suite {
    // Rasterisation never runs inside the window procedure or blocks input.
    pub fn sync(&mut self, desired: Option<Theme>, scale: f32) -> bool {
        let n = [32, 48, 64, 96].into_iter().min_by_key(|&size| (size as i32 - (scale * 32.).round() as i32).abs()).unwrap();
        let target = desired.filter(|_| crate::guard::protected()).map(|m| (m, n));
        let Some(key) = target else {
            self.stop();
            return self.state.dirty;
        };
        if let Some((built, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(data) => {
                    if built.0 == key.0 {
                        self.cache.push((*built, data));
                    }
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.pending = None;
                    return false;
                }
            }
        }
        if self.state.current == target {
            return self.pending.is_some();
        }
        self.cache.retain(|(built, _)| built.0 == key.0);
        let Some((_, data)) = self.cache.iter().find(|(built, _)| *built == key) else {
            if self.pending.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.pending = Some((key, rx));
                smooth_platform::util::thread("CNC cursors", move || {
                    let _ = tx.send(ROLES.map(|id| resource(key.0, id, n)).into());
                });
            }
            return true;
        };
        self.state.change(
            target,
            || {
                for (id, bytes) in ROLES.into_iter().zip(data) {
                    let Ok(cursor) = native(bytes, n) else { return false };
                    unsafe {
                        if SetSystemCursor(cursor, id).is_err() {
                            let _ = DestroyCursor(cursor);
                            return false;
                        }
                    }
                }
                true
            },
            restore,
        );
        self.state.dirty
    }
    pub fn stop(&mut self) {
        self.pending = None;
        self.cache.clear();
        self.state.change(None, || false, restore);
    }
}
impl Drop for Suite {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_roles_and_hotspots() {
        for &m in Theme::ALL {
            for n in [32, 48, 64, 96] {
                for id in ROLES {
                    let r = raster(m, id, n, 0.);
                    assert_eq!(r.rgba.len(), 4 * n * n);
                    assert!(r.rgba.chunks_exact(4).filter(|p| p[3] > 180).count() > n);
                    let (x, y) = r.hot;
                    assert!(x < n as u16 && y < n as u16);
                    assert!(r.rgba[(y as usize * n + x as usize) * 4 + 3] > 0 || id == OCR_WAIT);
                    {
                        let cursor = native(&resource(m, id, n), n).unwrap_or_else(|e| panic!("{id:?} {n}: {e}"));
                        unsafe {
                            let mut info = ICONINFO::default();
                            GetIconInfo(HICON(cursor.0), &mut info).unwrap();
                            DestroyCursor(cursor).unwrap();
                            use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
                            let mut bitmap = BITMAP::default();
                            let read = GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&mut bitmap as *mut BITMAP).cast()));
                            let _ = DeleteObject(info.hbmColor.into());
                            let _ = DeleteObject(info.hbmMask.into());
                            assert_ne!(read, 0);
                            assert_eq!((bitmap.bmWidth, bitmap.bmHeight), (n as i32, n as i32));
                            assert!(!info.fIcon.as_bool());
                            assert_eq!((info.xHotspot, info.yHotspot), (x as u32, y as u32), "{id:?} {n}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn rollback_and_retry() {
        let mut state = Applied::default();
        let key = Some((Theme::PorcelainWhite, 48));
        state.change(key, || true, || panic!());
        state.change(key, || panic!(), || panic!());
        assert_eq!(state.current, key);
        state.change(None, || panic!(), || true);
        assert!(!state.dirty && state.current.is_none());
        state.change(key, || false, || false);
        assert!(state.dirty && state.current.is_none());
        state.change(None, || panic!(), || true);
        assert!(!state.dirty);
        state.change(None, || panic!(), || panic!());
    }
}
