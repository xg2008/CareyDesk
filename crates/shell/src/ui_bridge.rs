//! Carey UI Bridge v1. Rectangles and radii are physical pixels. Colors are straight
//! sRGB #RRGGBBAA. Consumers paint the supplied tokens even for unknown material IDs.
//! Only the fields constructed below leave the process. Never serialize State or Config.
use crate::{
    careydesk::AnchorPx,
    overlay::{Overlay, Slot},
    state::{State, What},
    surface::px,
    tactile3d, views,
};
use serde::Serialize;
use serde_json::{json, Value};
use smooth_core::{
    color::Color,
    config::{Island, MaterialMode, MaterialTheme, WallpaperMode},
    store, Rect,
};
use smooth_platform::util;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::w,
    Win32::{
        Foundation::CloseHandle,
        Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO},
        System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE},
    },
};

pub const GAP_PX: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Anchor {
    center_x: i32,
    icon_left: i32,
    icon_top: i32,
    icon_width: i32,
    icon_height: i32,
    dock_top_y: i32,
    gap_px: i32,
    work_area: Area,
    dpi: u32,
    scale: f32,
    align: &'static str,
}

impl Anchor {
    fn new(m: &util::Monitor, k: f32, dock: Rect, icon: Rect, work_area: Area) -> Self {
        // Composition rounds the carrier origin independently of its local Direct2D layer.
        let dock = px(dock, k);
        let icon = px(icon, k);
        let x = m.x + dock.x as i32;
        let y = m.y + dock.y as i32;
        Self {
            center_x: x + icon.cx().round() as i32,
            icon_left: x + icon.x as i32,
            icon_top: y + icon.y as i32,
            icon_width: icon.w as i32,
            icon_height: icon.h as i32,
            dock_top_y: y,
            gap_px: GAP_PX,
            work_area,
            dpi: (m.scale * 96.).round() as u32,
            scale: m.scale,
            align: "center_above",
        }
    }

    fn position(self) -> AnchorPx {
        let w = self.work_area;
        AnchorPx { icon_cx: self.center_x, bar_top: self.dock_top_y, work_left: w.left, work_top: w.top, work_right: w.right, work_bottom: w.bottom }
    }

    fn legacy(self, screen: Area, ms: u64) -> Value {
        json!({
            "iconCx": self.center_x, "barTop": self.dock_top_y,
            "screenLeft": screen.left, "screenTop": screen.top,
            "screenWidth": screen.right - screen.left, "screenHeight": screen.bottom - screen.top,
            "workLeft": self.work_area.left, "workTop": self.work_area.top,
            "workRight": self.work_area.right, "workBottom": self.work_area.bottom,
            "updatedAt": ms / 1000, "updatedAtMs": ms, "dpi": self.dpi, "scale": self.scale,
            "iconLeft": self.icon_left, "iconTop": self.icon_top,
            "iconWidth": self.icon_width, "iconHeight": self.icon_height, "gapPx": self.gap_px
        })
    }
}

fn rgba(c: Color) -> String {
    let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

fn material(m: MaterialTheme, k: f32) -> Value {
    let c = tactile3d::palette(m);
    let (bottom, raised, _) = tactile3d::relief_colors(m);
    let well = tactile3d::well_colors(m).1;
    let id = serde_json::to_value(m).expect("material name");
    json!({
        "id": id.as_str().expect("unit variant").replace('-', "_"), "dark": c.dark,
        "surfaceRgba": rgba(c.tint.0), "elevatedRgba": rgba(raised),
        "recessedWellRgba": rgba(well), "cardBgRgba": rgba(c.card),
        "borderTopRgba": rgba(c.rim), "borderBottomRgba": rgba(bottom),
        "dividerRgba": rgba(c.line), "accentRgba": rgba(c.accent),
        "textPrimaryRgba": rgba(c.text), "textSecondaryRgba": rgba(c.dim),
        "cornerRadiusPx": (views::radius(&What::Home, 0.) * k).round() as u32,
        "cardRadiusPx": (tactile3d::CARD_RADIUS * k).round() as u32,
        "blurMode": if c.tint.0.a < 1. { "acrylic" } else { "backdrop" },
        "glassOpacity": c.tint.0.a, "tactileDepth": tactile3d::DEPTH
    })
}

// Compare the inputs, excluding timestamps, before scheduling any disk work.
#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    monitor: isize,
    screen: Area,
    anchor: Anchor,
    k: f32,
    theme: MaterialTheme,
    mode: MaterialMode,
    system_dark: bool,
    prefer_frost: bool,
    wallpaper: WallpaperMode,
    accent: Color,
}

impl Snapshot {
    fn capture(st: &State, s: &Overlay) -> Option<Self> {
        let dock = s.surface(Slot::Bar(Island::Apps))?;
        let icon = dock.page.out.clash_icon?;
        let m = &s.m;
        let screen = Area { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = if unsafe { GetMonitorInfoW(HMONITOR(m.id as _), &mut info).as_bool() } {
            let r = info.rcWork;
            Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
        } else {
            screen
        };
        let b = &st.cfg.bar;
        Some(Self {
            monitor: m.id,
            screen,
            anchor: Anchor::new(m, s.scale, dock.rect, icon, work),
            k: s.scale,
            theme: st.material(),
            mode: b.material_mode,
            system_dark: st.look.dark,
            prefer_frost: b.prefer_frost,
            wallpaper: b.wallpaper,
            accent: st.accent,
        })
    }

    fn document(self, ms: u64) -> Value {
        json!({
            "schemaVersion": 1, "updatedAtMs": ms, "producer": smooth_core::APP,
            "producerVersion": env!("CARGO_PKG_VERSION"), "material": material(self.theme, self.k),
            "anchor": self.anchor
        })
    }

    fn write(self, local: &Path, roaming: Option<&Path>, ms: u64) -> std::io::Result<()> {
        let old = self.anchor.legacy(self.screen, ms);
        // Each file is atomically replaced. Publish v1 last as the commit point.
        let legacy = store::save(&local.join("clash-anchor.json"), &old);
        let compat = roaming.filter(|p| *p != local).map(|dir| store::save(&dir.join("clash-anchor.json"), &old));
        store::save(&local.join("ui-bridge.json"), &self.document(ms))?;
        legacy?;
        compat.transpose()?;
        Ok(())
    }
}

type AfterWrite = Box<dyn FnOnce(AnchorPx) + Send>;

pub struct Bridge {
    last: Option<Snapshot>,
    retry: Arc<AtomicBool>,
    tx: mpsc::Sender<(Snapshot, Option<AfterWrite>)>,
}

impl Bridge {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<(Snapshot, Option<AfterWrite>)>();
        let retry = Arc::new(AtomicBool::new(false));
        let failed = retry.clone();
        util::thread("ui-bridge", move || {
            let local = util::data_dir();
            let roaming = std::env::var_os("APPDATA").filter(|_| std::env::var_os("SMOOTH_HOME").is_none()).map(|dir| std::path::PathBuf::from(dir).join(smooth_core::APP));
            let mut last_theme = None;
            for (snap, after) in rx {
                let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                let mut written = false;
                for attempt in 0..3 {
                    if attempt > 0 {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    if snap.write(&local, roaming.as_deref(), ms).is_ok() {
                        unsafe {
                            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\CareyDeskUiBridgeChanged")) {
                                let _ = SetEvent(event);
                                let _ = CloseHandle(event);
                            }
                        }
                        // Notify native consumers only once the matching tokens are readable.
                        if last_theme.replace(snap.theme).is_some_and(|m| m != snap.theme) {
                            unsafe {
                                use windows::Win32::UI::WindowsAndMessaging::*;
                                let msg = RegisterWindowMessageW(w!("WinRustStyleChanged"));
                                if msg != 0 {
                                    let _ = PostMessageW(Some(HWND_BROADCAST), msg, Default::default(), Default::default());
                                }
                            }
                        }
                        written = true;
                        break;
                    }
                }
                failed.store(!written, Ordering::Relaxed);
                // The existing toggle starts its own thread. A locked file must never disable the button.
                if let Some(run) = after {
                    run(snap.anchor.position());
                }
            }
        });
        Self { tx, last: None, retry }
    }

    pub fn publish(&mut self, st: &State, screens: &[Overlay], clicked: Option<isize>, after: Option<AfterWrite>) {
        // Stay on the last clicked monitor across repaints, falling back to the main dock.
        let preferred = clicked.or(self.last.map(|s| s.monitor)).unwrap_or(st.main);
        let screen = screens.iter().filter(|s| s.has_dock(st) && s.surface(Slot::Bar(Island::Apps)).is_some()).min_by_key(|s| (s.m.id != preferred, s.m.id != st.main));
        let Some(snap) = screen.and_then(|s| Snapshot::capture(st, s)) else { return };
        if clicked.is_some() || self.last != Some(snap) || self.retry.swap(false, Ordering::Relaxed) {
            self.last = Some(snap);
            let _ = self.tx.send((snap, after));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;

    #[test]
    fn private_v1_and_legacy_follow_the_same_physical_icon_across_materials() {
        let root = std::env::temp_dir().join(format!("careydesk-bridge-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let legacy = root.join("roaming");
        let m = util::Monitor { id: 7, name: "not exported".into(), x: -3840, y: -240, w: 3840, h: 2160, scale: 2., primary: false };
        let work = Area { left: -3840, top: -240, right: 0, bottom: 1780 };
        let screen = Area { bottom: 1920, ..work };
        let anchor = Anchor::new(&m, 2., rect(200., 1018., 1520., 54.), rect(1330., 19.5, 15., 15.), work);
        let read = |p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap();
        let mut colors = std::collections::HashSet::new();
        for (&theme, id) in MaterialTheme::ALL.iter().zip(["matte_obsidian", "porcelain_white", "translucent_frost"]) {
            let snap = Snapshot {
                monitor: m.id,
                screen,
                anchor,
                k: 2.,
                theme,
                mode: MaterialMode::Manual(theme),
                system_dark: true,
                prefer_frost: false,
                wallpaper: WallpaperMode::Off,
                accent: Color::WHITE,
            };
            let ms = 1_800_000_000_001 + colors.len() as u64;
            snap.write(&root, Some(&legacy), ms).unwrap();
            let doc = read(root.join("ui-bridge.json"));
            let old = read(root.join("clash-anchor.json"));
            assert_eq!(old, read(legacy.join("clash-anchor.json")));
            assert_eq!(doc.as_object().unwrap().len(), 6);
            assert_eq!(doc["schemaVersion"], 1);
            assert_eq!(doc["producer"], "CareyDesk");
            assert_eq!(doc["producerVersion"], env!("CARGO_PKG_VERSION"));
            assert_eq!(doc["updatedAtMs"], ms);
            assert_eq!(old["updatedAtMs"], ms);
            assert_eq!(old["updatedAt"], ms / 1000);
            assert_eq!(old["screenHeight"], 2160);
            assert_eq!(old["workBottom"], 1780);
            let a = &doc["anchor"];
            assert_eq!(
                a,
                &json!({
                    "centerX": -765, "iconLeft": -780, "iconTop": 1835, "iconWidth": 30, "iconHeight": 30,
                    "dockTopY":1796, "gapPx":10, "workArea":work, "dpi":192, "scale":2.0, "align":"center_above"
                })
            );
            assert_eq!(a["centerX"], old["iconCx"]);
            assert_eq!(a["dockTopY"], old["barTop"]);
            for key in ["iconLeft", "iconTop", "iconWidth", "iconHeight", "dpi", "scale", "gapPx"] {
                assert_eq!(a[key], old[key]);
            }
            let t = &doc["material"];
            assert_eq!(t.as_object().unwrap().len(), 17);
            assert_eq!(t["id"], id);
            let c = tactile3d::palette(theme);
            assert_eq!(t["dark"], c.dark);
            assert_eq!(t["surfaceRgba"], rgba(c.tint.0));
            assert_eq!(t["accentRgba"], rgba(c.accent));
            assert_eq!(t["textPrimaryRgba"], rgba(c.text));
            assert!(colors.insert(t["surfaceRgba"].clone()));
            for field in ["surface", "elevated", "recessedWell", "cardBg", "borderTop", "borderBottom", "divider", "accent", "textPrimary", "textSecondary"] {
                let color = t[format!("{field}Rgba")].as_str().unwrap();
                assert!(color.len() == 9 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()));
            }
            assert!(matches!(t["blurMode"].as_str(), Some("acrylic" | "mica" | "backdrop")));
            for key in ["cornerRadiusPx", "cardRadiusPx", "glassOpacity", "tactileDepth"] {
                assert!(t[key].as_f64().unwrap() > 0.);
            }
            assert!(!root.join("ui-bridge.tmp").exists());
        }
        assert_eq!(colors.len(), 3);
        std::fs::remove_dir_all(root).unwrap();
    }
}
