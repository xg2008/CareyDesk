//! A reversible child of Explorer. Never call SPI_SETDESKWALLPAPER or change
//! Explorer styles: destroying our targets reveals even slideshows and per-display pictures.
use smooth_compose::{Bitmap, Gfx, Layer};
use smooth_core::config::WallpaperFit;
use smooth_core::config::{MaterialTheme as Theme, WallpaperMode as Mode};
use smooth_platform::{util, wallpaper, wins};
use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};
use windows::{
    core::{w, Error, Interface, Result, BOOL, HSTRING},
    Media::{
        Core::MediaSource,
        Playback::{MediaPlaybackState, MediaPlayer, MediaPlayerSurface},
    },
    Storage::StorageFile,
    Win32::{Foundation::*, Graphics::Gdi::*, System::WinRT::Composition::ICompositorDesktopInterop, UI::WindowsAndMessaging::*},
    UI::Composition::{CompositionStretch, CompositionSurfaceBrush, Desktop::DesktopWindowTarget},
};
use windows_numerics::Vector2;

pub fn slot(mode: Mode, theme: Theme) -> Theme {
    match mode {
        Mode::BlackGold => Theme::MatteObsidian,
        Mode::WhiteGold => Theme::PorcelainWhite,
        Mode::Shadow => Theme::TranslucentFrost,
        Mode::FollowMaterial | Mode::Off => theme,
    }
}
fn stem(m: Theme) -> &'static str {
    match m {
        Theme::MatteObsidian => "blackgold",
        Theme::PorcelainWhite => "whitegold",
        Theme::TranslucentFrost => "shadow",
    }
}
const TYPES: [&str; 5] = ["mp4", "jpg", "png", "webp", "jpeg"];
fn roots() -> Vec<PathBuf> {
    let mut r = vec![crate::app::file("wallpapers")];
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)) {
        r.push(dir.join("wallpapers"));
    }
    r
}
fn candidates(m: Theme, dirs: &[PathBuf]) -> Vec<PathBuf> {
    dirs.iter().flat_map(|d| TYPES.map(|ext| d.join(format!("{}.{ext}", stem(m))))).filter(|p| p.metadata().is_ok_and(|f| f.is_file() && f.len() > 0)).collect()
}
pub fn resolve(m: Theme) -> Option<PathBuf> {
    candidates(m, &roots()).into_iter().next()
}

// Run on the picker thread. Stage on the same volume, keep the old file and
// publish only a complete copy. The desktop never has to read a partial MP4.
pub fn import(m: Theme, src: &Path) -> io::Result<()> {
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if !TYPES.contains(&ext.as_str()) || src.metadata()?.len() == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dir = crate::app::file("wallpapers");
    fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("{}.{ext}", stem(m)));
    if src == dest {
        return Ok(());
    }
    let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tmp = dir.join(format!(".import-{id}"));
    let save = || {
        fs::copy(src, &tmp)?;
        if dest.exists() {
            fs::hard_link(&dest, dir.join(format!("{}-{id}.{ext}", stem(m))))?;
        }
        fs::rename(&tmp, &dest)
    };
    let result = save();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(PartialEq, Debug)]
enum Action {
    Restore,
    Pause,
    Play,
}
fn action(enabled: bool, has_asset: bool, visible: bool, saver: bool, fullscreen: bool, covered: bool) -> Action {
    if !enabled || !has_asset {
        Action::Restore
    } else if !visible || saver || fullscreen || covered {
        Action::Pause
    } else {
        Action::Play
    }
}

fn worker() -> Result<HWND> {
    unsafe {
        let pg = FindWindowW(w!("Progman"), None)?;
        let mut out = 0;
        SendMessageTimeoutW(pg, 0x052c, WPARAM(0xd), LPARAM(1), SMTO_ABORTIFHUNG, 800, Some(&mut out));
        let valid = |h: HWND| wins::pid(h) == wins::pid(pg) && FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_err();
        // Windows 11 raised desktop: both the wallpaper WorkerW and DefView
        // are children of Progman. Older shells use two top-level siblings.
        if FindWindowExW(Some(pg), None, w!("SHELLDLL_DefView"), None).is_ok() {
            if let Ok(h) = FindWindowExW(Some(pg), None, w!("WorkerW"), None) {
                if valid(h) {
                    return Ok(h);
                }
            }
        }
        let mut h = GetTopWindow(None)?;
        loop {
            if wins::pid(h) == wins::pid(pg) && FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok() {
                let next = FindWindowExW(None, Some(h), w!("WorkerW"), None)?;
                if valid(next) {
                    return Ok(next);
                }
                return Err(Error::from(E_FAIL));
            }
            h = GetWindow(h, GW_HWNDNEXT)?;
        }
    }
}

struct Coverage {
    monitor: isize,
    region: HRGN,
    full: bool,
    covered: bool,
}
unsafe extern "system" fn subtract(h: HWND, l: LPARAM) -> BOOL {
    let c = unsafe { &mut *(l.0 as *mut Coverage) };
    unsafe {
        if !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || wins::pid(h) == std::process::id()
            || wins::cloaked(h)
            || matches!(wins::class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
        {
            return BOOL(1);
        }
        if wins::fullscreen(util::id(h)) == Some(c.monitor) {
            c.full = true;
            return BOOL(0);
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0) == 0 {
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_ok() {
                let cut = CreateRectRgnIndirect(&r);
                c.covered = CombineRgn(Some(c.region), Some(c.region), Some(cut), RGN_DIFF) == NULLREGION;
                let _ = DeleteObject(cut.into());
                if c.covered {
                    return BOOL(0);
                }
            }
        }
    }
    BOOL(1)
}
fn blocked(monitors: &[util::Monitor]) -> (bool, bool) {
    unsafe {
        let mut c = Coverage { monitor: monitors[0].id, region: CreateRectRgn(0, 0, 0, 0), full: false, covered: false };
        for m in monitors {
            let r = CreateRectRgn(m.x, m.y, m.x + m.w, m.y + m.h);
            CombineRgn(Some(c.region), Some(c.region), Some(r), RGN_OR);
            let _ = DeleteObject(r.into());
        }
        let _ = EnumWindows(Some(subtract), LPARAM((&mut c as *mut Coverage) as isize));
        let _ = DeleteObject(c.region.into());
        (c.full, c.covered)
    }
}

struct Child(HWND);
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            if wins::pid(self.0) == std::process::id() {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}
struct Screen {
    _extension: Option<Layer>,
    _original: wallpaper::Picture,
    _target: DesktopWindowTarget,
    child: Child,
    base: windows::UI::Composition::SpriteVisual,
    rig: Option<crate::gaze::Rig>,
}
struct Movie {
    player: MediaPlayer,
    _surface: MediaPlayerSurface,
    running: bool,
}
impl Drop for Movie {
    fn drop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}
struct Scene {
    source: CompositionSurfaceBrush,
    aspect: Option<f32>,
    awake: bool,
    screens: Vec<Screen>,
    movie: Option<Movie>,
    _still: Option<Layer>,
    shown: bool,
    opened: Instant,
}
impl Scene {
    fn open(gfx: &Rc<Gfx>, path: &Path) -> Result<Self> {
        let c = &gfx.compositor;
        let mut movie = None;
        let mut still = None;
        let mut aspect = None;
        let brush: CompositionSurfaceBrush;
        if path.extension().is_some_and(|e| e == "mp4") {
            // Windows.Media.Playback uses the system MF pipeline and gives DWM
            // its DXGI surface directly. No frame polling, audio session or CPU copy.
            let player = MediaPlayer::new()?;
            player.CommandManager()?.SetIsEnabled(false)?;
            player.SetAutoPlay(false)?;
            player.SetIsMuted(true)?;
            player.SetIsLoopingEnabled(true)?;
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
            let source = MediaSource::CreateFromStorageFile(&file)?;
            let surface = player.GetSurface(c)?;
            brush = c.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?;
            player.SetSource(&source)?;
            movie = Some(Movie { player, _surface: surface, running: false });
        } else {
            let image = smooth_platform::image::load(&path.to_string_lossy(), 8192)?;
            aspect = Some(image.w as f32 / image.h as f32);
            let layer = gfx.layer()?;
            let b = Bitmap::new(image.w, image.h, image.bgra);
            layer.paint(image.w as f32, image.h as f32, 1., |p| p.image(&b, p.area(), 0., 1.))?;
            brush = layer.brush().clone();
            still = Some(layer);
        }
        brush.SetStretch(CompositionStretch::UniformToFill)?;
        brush.SetHorizontalAlignmentRatio(0.5)?;
        brush.SetVerticalAlignmentRatio(0.5)?;
        Ok(Self { source: brush, aspect, awake: false, screens: vec![], movie, _still: still, shown: false, opened: Instant::now() })
    }
    fn create(gfx: &Rc<Gfx>, monitors: &[util::Monitor], path: &Path) -> Result<Self> {
        let mut scene = Self::open(gfx, path)?;
        let c = &gfx.compositor;
        let host = worker()?;
        if monitors.is_empty() {
            return Err(Error::from(E_FAIL));
        }
        for m in monitors {
            let original = wallpaper::current(m.x, m.y);
            let mut pos = POINT { x: m.x, y: m.y };
            let (child, target) = unsafe {
                ScreenToClient(host, &mut pos).ok()?;
                let child = Child(CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
                    w!("Static"),
                    w!("CareyDesk.Wallpaper"),
                    WS_CHILD | WS_DISABLED,
                    pos.x,
                    pos.y,
                    m.w,
                    m.h,
                    Some(host),
                    None,
                    None,
                    None,
                )?);
                let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(child.0, false)?;
                (child, target)
            };
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: m.w as f32, Y: m.h as f32 })?;
            v.SetBrush(&scene.source)?;
            target.SetRoot(&v)?;
            scene.screens.push(Screen { _extension: None, _original: original, child, _target: target, base: v, rig: None });
        }
        Ok(scene)
    }
    fn update(&mut self, play: bool) -> Result<()> {
        self.awake = play;
        if !play {
            for rig in self.screens.iter_mut().filter_map(|s| s.rig.as_mut()) {
                rig.pause();
            }
        }
        if self.screens.iter().any(|s| unsafe { !IsWindow(Some(s.child.0)).as_bool() }) {
            return Err(Error::from(E_FAIL));
        }
        if let Some(m) = &mut self.movie {
            if play != m.running {
                if play {
                    m.player.Play()?;
                    self.opened = Instant::now();
                } else {
                    m.player.Pause()?;
                }
                m.running = play;
            }
            if !play {
                return Ok(());
            }
            let session = m.player.PlaybackSession()?;
            if session.PlaybackState()? == MediaPlaybackState::None && self.opened.elapsed() > Duration::from_secs(2) {
                return Err(Error::from(E_FAIL));
            }
            if !self.shown && (session.NaturalVideoWidth()? == 0 || session.Position()?.Duration <= 0) {
                if self.opened.elapsed() > Duration::from_secs(10) {
                    return Err(Error::from(E_FAIL));
                }
                return Ok(());
            }
            if self.aspect.is_none() && session.NaturalVideoHeight()? > 0 {
                self.aspect = Some(session.NaturalVideoWidth()? as f32 / session.NaturalVideoHeight()? as f32);
            }
        }
        if play && !self.shown {
            for s in &self.screens {
                unsafe {
                    SetWindowPos(s.child.0, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW)?;
                }
            }
            self.shown = true;
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Engine {
    displays: std::collections::HashMap<isize, Playback>,
}
impl Engine {
    pub fn reset(&mut self) {
        self.displays.clear();
    }
    pub fn tracking(&self) -> bool {
        self.displays.values().any(Playback::tracking)
    }
    pub fn frame(&mut self) -> bool {
        let mut moving = false;
        for screen in self.displays.values_mut() {
            moving |= screen.frame();
        }
        moving
    }
    pub fn tick(&mut self, gfx: &Rc<Gfx>, bar: &smooth_core::config::Bar, theme: Theme, visible: bool, covered: &[isize]) -> u64 {
        if bar.wallpaper == Mode::Off {
            self.reset();
            return 5000;
        }
        let monitors = util::monitors();
        self.displays.retain(|id, _| monitors.iter().any(|m| m.id == *id));
        monitors.iter().map(|m| self.displays.entry(m.id).or_default().tick(gfx, bar.wallpaper, theme, visible && !covered.contains(&m.id), bar.gaze, m, bar.wallpaper_fit)).min().unwrap_or(1000)
    }
}

// None keeps the original DirectComposition UniformToFill path, including 16:9.
pub fn content_size(w: f32, h: f32, aspect: f32, fit: WallpaperFit) -> Option<(f32, f32)> {
    if !aspect.is_finite() || aspect <= 0. {
        return None;
    }
    let wide = w / h > 2. && (aspect - 16. / 9.).abs() < 0.025;
    if fit == WallpaperFit::Contain || (fit == WallpaperFit::SmartUltrawide && wide) {
        Some((w.min(h * aspect), h.min(w / aspect)))
    } else {
        None
    }
}
fn feather(distance: f32, span: f32) -> f32 {
    let t = (distance / span).clamp(0., 1.);
    1. - t * t * (3. - 2. * t)
}
pub fn extension(theme: Theme, ratio: f32, aspect: f32) -> Rc<Bitmap> {
    // Pre-multiplied overlay, rasterized once. No readback of video frames.
    let (w, h) = (1536u32, (1536. / aspect).round() as u32);
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        let y = (j as f32 + 0.5) / h as f32 - 0.5;
        for i in 0..w {
            let x = ((i as f32 + 0.5) / w as f32 - 0.5).abs();
            let a = feather(0.5 * ratio - x, 0.075 * ratio);
            let glow = (1. - (2. * x * x + 1.6 * y * y)).max(0.);
            let bgr = match theme {
                Theme::PorcelainWhite => {
                    let vein = (37. * x + 17. * y + 2. * (12. * x - 9. * y).sin()).sin();
                    let v = 229. + 19. * glow + 1.8 * vein - 2.5 * vein.powi(12);
                    [v + 6., v + 2., v]
                }
                Theme::MatteObsidian => [3. * glow, 5. * glow, 8. * glow],
                Theme::TranslucentFrost => [12. + 18. * glow, 9. + 13. * glow, 7. + 10. * glow],
            };
            bytes.extend(bgr.map(|v| (a * v).round() as u8));
            bytes.push((255. * a).round() as u8);
        }
    }
    Bitmap::new(w, h, bytes)
}
fn fit_scene(gfx: &Rc<Gfx>, scene: &mut Scene, m: &util::Monitor, theme: Theme, fit: WallpaperFit, aspect: f32) -> Result<Option<util::Monitor>> {
    let (w, h) = (m.w as f32, m.h as f32);
    let Some((cw, ch)) = content_size(w, h, aspect, fit) else { return Ok(None) };
    let s = &mut scene.screens[0];
    let c = &gfx.compositor;
    let root = c.CreateSpriteVisual()?;
    root.SetSize(Vector2 { X: w, Y: h })?;
    root.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
    let frame = c.CreateContainerVisual()?;
    frame.SetOffset(windows_numerics::Vector3 { X: (w - cw) / 2., Y: (h - ch) / 2., Z: 0. })?;
    s.base.SetSize(Vector2 { X: cw, Y: ch })?;
    s._target.SetRoot(&root)?;
    frame.Children()?.InsertAtTop(&s.base)?;
    root.Children()?.InsertAtTop(&frame)?;
    if fit == WallpaperFit::SmartUltrawide {
        let layer = gfx.layer()?;
        let bmp = extension(theme, cw / w, w / h);
        layer.paint(1536., (1536. * h / w).round(), 1., |p| p.image(&bmp, p.area(), 0., 1.))?;
        layer.brush().SetStretch(CompositionStretch::Fill)?;
        let halo = c.CreateSpriteVisual()?;
        halo.SetSize(Vector2 { X: w, Y: h })?;
        halo.SetBrush(layer.brush())?;
        root.Children()?.InsertAtTop(&halo)?;
        s._extension = Some(layer);
    }
    let mut content = m.clone();
    content.x += ((w - cw) / 2.).round() as i32;
    content.y += ((h - ch) / 2.).round() as i32;
    content.w = cw.round() as i32;
    content.h = ch.round() as i32;
    Ok(Some(content))
}

#[derive(Default)]
struct Playback {
    fit: WallpaperFit,
    fitted: bool,
    content: Option<util::Monitor>,
    gaze: bool,
    rig_ready: bool,
    scene: Option<Scene>,
    files: Vec<(PathBuf, Option<SystemTime>)>,
    index: usize,
    monitors: Vec<util::Monitor>,
    generation: u64,
}
impl Playback {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn tracking(&self) -> bool {
        self.scene.as_ref().is_some_and(|s| s.shown && s.awake && s.screens.iter().any(|v| v.rig.is_some()))
    }
    pub fn frame(&mut self) -> bool {
        if !self.tracking() {
            return false;
        }
        let now = Instant::now();
        let pointer = util::cursor();
        let mut moving = false;
        for (s, m) in self.scene.as_mut().unwrap().screens.iter_mut().zip(&self.monitors) {
            if let Some(rig) = &mut s.rig {
                let inside = pointer.0 >= m.x && pointer.0 < m.x + m.w && pointer.1 >= m.y && pointer.1 < m.y + m.h;
                let content = self.content.as_ref().unwrap_or(m);
                let point = if inside { pointer } else { (content.x + content.w / 2, content.y + content.h / 2) };
                moving |= rig.frame(content, point, now).unwrap_or(false);
            }
        }
        moving
    }
    fn tick(&mut self, gfx: &Rc<Gfx>, mode: Mode, theme: Theme, visible: bool, gaze: bool, monitor: &util::Monitor, fit: WallpaperFit) -> u64 {
        let theme = slot(mode, theme);
        let gaze = gaze && theme != Theme::MatteObsidian;
        let files: Vec<_> = if mode == Mode::Off {
            vec![]
        } else {
            candidates(theme, &roots())
                .into_iter()
                .map(|p| {
                    let modified = p.metadata().and_then(|m| m.modified()).ok();
                    (p, modified)
                })
                .collect()
        };
        let monitors = vec![monitor.clone()];
        if self.fit != fit || self.files != files || self.monitors != monitors || self.generation != gfx.generation() {
            self.reset();
            self.fit = fit;
            self.files = files;
            self.monitors = monitors;
            self.generation = gfx.generation();
        }
        if self.gaze != gaze {
            self.gaze = gaze;
            self.rig_ready = false;
            if let Some(scene) = &mut self.scene {
                for screen in &mut scene.screens {
                    screen.rig = None;
                }
            }
        }
        let saver = !self.files.is_empty() && crate::cursor_trail::saver();
        let (full, covered) = if visible && !saver && !self.monitors.is_empty() { blocked(&self.monitors) } else { (false, false) };
        match action(mode != Mode::Off, !self.files.is_empty(), visible, saver, full, covered) {
            Action::Restore => {
                self.reset();
                return 5000;
            }
            Action::Pause => {
                if let Some(s) = &mut self.scene {
                    if s.update(false).is_err() {
                        self.scene = None;
                    }
                }
                return 1000;
            }
            Action::Play => {}
        }
        while let Some((path, _)) = self.files.get(self.index) {
            if self.scene.is_none() {
                self.rig_ready = false;
                self.fitted = false;
                self.content = None;
                self.scene = Scene::create(gfx, &self.monitors, path).ok();
            }
            if let Some(scene) = &mut self.scene {
                if scene.update(true).is_ok() {
                    if scene.shown && !self.rig_ready {
                        if let Some(aspect) = scene.aspect {
                            if !self.fitted {
                                match fit_scene(gfx, scene, monitor, theme, fit, aspect) {
                                    Ok(content) => self.content = content,
                                    Err(_) => {
                                        self.scene = None;
                                        self.index += 1;
                                        continue;
                                    }
                                }
                                self.fitted = true;
                            }
                            self.rig_ready = true;
                            if let Some(marks) = crate::gaze::Marks::load(theme, gaze, path) {
                                for s in &mut scene.screens {
                                    s.rig = crate::gaze::Rig::build(gfx, &s.base, &scene.source, marks, aspect)
                                        .and_then(|mut rig| {
                                            if self.content.is_some() {
                                                rig.fit_exactly()?;
                                            }
                                            Ok(rig)
                                        })
                                        .ok();
                                }
                            }
                        }
                    }
                    return if !scene.shown {
                        100
                    } else if scene.movie.is_some() {
                        500
                    } else {
                        3000
                    };
                }
            }
            self.scene = None;
            self.index += 1;
        }
        // A missing codec or invalid file must never expose a blank child.
        // Retry transient failures after Explorer or the graphics driver recovers.
        self.index = 0;
        30_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offscreen_gaze_surfaces() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let mut monitor = util::monitors().remove(0);
        (monitor.x, monitor.y, monitor.w, monitor.h) = (-3840, 0, 3840, 2160);
        let mut paths = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("res/mediadock_m.png")];
        for name in ["CAREY_GAZE_STILL", "CAREY_GAZE_MP4"] {
            if let Some(path) = std::env::var_os(name) {
                paths.push(path.into());
            }
        }
        for path in paths {
            let mut scene = Scene::open(&gfx, &path)?;
            let start = Instant::now();
            loop {
                scene.update(true)?;
                if scene.shown {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(10));
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            let base = gfx.compositor.CreateSpriteVisual()?;
            base.SetSize(Vector2 { X: 3840., Y: 2160. })?;
            base.SetBrush(&scene.source)?;
            for m in [Theme::PorcelainWhite, Theme::TranslucentFrost] {
                let marks = crate::gaze::Marks::load(m, true, &path).unwrap();
                let mut rig = crate::gaze::Rig::build(&gfx, &base, &scene.source, marks, scene.aspect.unwrap())?;
                assert!(rig.frame(&monitor, (0, 2160), Instant::now())?);
                assert!(base.Offset()?.X < 0.);
                rig.pause();
                drop(rig);
                assert_eq!(base.Children()?.Count()?, 0);
                assert_eq!(base.Offset()?.X, 0.);
            }
            scene.update(false)?;
            assert!(!scene.awake);
        }
        Ok(())
    }
    #[test]
    fn ultrawide_fit_feather_and_independent_pause() {
        for w in [3440., 5120.] {
            assert_eq!(content_size(w, 1440., 16. / 9., WallpaperFit::SmartUltrawide), Some((2560., 1440.)));
            assert_eq!(content_size(w, 1440., 16. / 9., WallpaperFit::Cover), None);
        }
        assert_eq!(content_size(3840., 2160., 16. / 9., WallpaperFit::SmartUltrawide), None);
        assert_eq!(content_size(1080., 1920., 16. / 9., WallpaperFit::Contain), Some((1080., 607.5)));
        assert_eq!([0., 0.5, 1.].map(|d| feather(d, 1.)), [1., 0.5, 0.]);
        for step in 0..100 {
            assert!(feather(step as f32, 100.) >= feather(step as f32 + 1., 100.));
        }
        for full in [true, false] {
            assert_eq!([1, 2].map(|id| action(true, true, true, false, full && id == 2, false)), [Action::Play, if full { Action::Pause } else { Action::Play }]);
        }
    }
    #[test]
    fn priority_and_empty_fallback() {
        let root = std::env::temp_dir().join(format!("carey-slot-{}-{:?}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        let dirs = [root.join("user"), root.join("app")];
        for d in &dirs {
            fs::create_dir_all(d).unwrap();
        }
        for (theme, fixed, name) in [(Theme::MatteObsidian, Mode::BlackGold, "blackgold"), (Theme::PorcelainWhite, Mode::WhiteGold, "whitegold"), (Theme::TranslucentFrost, Mode::Shadow, "shadow")] {
            assert_eq!(slot(Mode::default(), theme), theme);
            assert_eq!(slot(fixed, Theme::TranslucentFrost), theme);
            assert!(candidates(theme, &dirs).is_empty());
            for (dir, ext) in [(1, "jpg"), (1, "mp4"), (0, "webp"), (0, "mp4")] {
                let p = dirs[dir].join(format!("{name}.{ext}"));
                fs::write(&p, [1]).unwrap();
                assert_eq!(candidates(theme, &dirs)[0], p);
            }
            for p in candidates(theme, &dirs) {
                fs::remove_file(p).unwrap();
            }
        }
        for d in &dirs {
            fs::remove_dir(d).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn power_visibility_and_restore() {
        for bits in 0..64 {
            let b = |n| bits & (1 << n) != 0;
            let a = action(b(0), b(1), b(2), b(3), b(4), b(5));
            assert_eq!(
                a,
                if bits & 3 != 3 {
                    Action::Restore
                } else if bits == 7 {
                    Action::Play
                } else {
                    Action::Pause
                }
            );
        }
        let mut e = Playback::default();
        e.files.push(("mock".into(), None));
        e.reset();
        e.reset();
        assert!(e.files.is_empty() && e.scene.is_none());
    }
}

/// Optional integration fixture, ordinary CI never touches Explorer. No target
/// is shown and the Windows setting is not written, even during this probe.
#[test]
fn native_hidden_target_and_loop() -> Result<()> {
    let Some(dir) = std::env::var_os("CAREY_WALL_FIXTURES") else { return Ok(()) };
    use windows::Win32::System::WinRT::*;
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
    }
    let _q =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    let gfx = Gfx::new()?;
    let monitors = util::monitors();
    assert!(!monitors.is_empty());
    for name in ["frame.jpg", "frame.png", "frame.webp", "h264.mp4", "h265.mp4"] {
        let path = Path::new(&dir).join(name);
        if !path.exists() {
            continue;
        }
        eprintln!("opening {name}");
        let mut s = Scene::create(&gfx, &monitors, &path)?;
        let h = s.screens[0].child.0;
        assert!(!unsafe { IsWindowVisible(h) }.as_bool());
        if let Some(m) = &s.movie {
            let session = m.player.PlaybackSession()?;
            m.player.Play()?;
            let start = Instant::now();
            let mut last = 0;
            let mut loops = 0;
            while start.elapsed() < Duration::from_secs(6) && loops < 2 {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                let pos = session.Position()?.Duration;
                if pos < last {
                    loops += 1;
                }
                last = pos;
                std::thread::sleep(Duration::from_millis(24));
            }
            eprintln!("{name} loops {loops}, size {}x{}, state {:?}", session.NaturalVideoWidth()?, session.NaturalVideoHeight()?, session.PlaybackState()?);
            assert!(loops >= 1 && session.NaturalVideoWidth()? > 0);
            assert!(m.player.IsMuted()?);
            m.player.Pause()?;
            m.player.Play()?;
        }
        s.update(false)?;
        drop(s);
        assert!(!unsafe { IsWindow(Some(h)) }.as_bool());
    }
    Ok(())
}
