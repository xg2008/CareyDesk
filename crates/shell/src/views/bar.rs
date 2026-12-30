//! The bar: the islands and the pill at rest.
use crate::jelly::{micro, Tile, Tool};
use crate::state::*;
use crate::tactile3d::{self, AppIcon, Content, Sculpture};
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::agents::Phase;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::IconStyle;
use smooth_core::config::{Ai, Count, Detail, DiskShows, Island};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 54.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    if i == Island::Apps {
        return (dock(st, sh, ctx, None), PILL_H);
    }
    let h = if i == Island::Pill { pill_height(st) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if i == Island::Apps {
        ui.c = tactile3d::palette(st.material());
        dock(st, sh, ctx, Some(ui));
        for spot in &mut ui.out.spots {
            super::dock_tip::bind(st, spot);
        }
        return;
    }
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, i);
        // Without words on it, it says them when pointed at.
        s.tip = (i == Island::Ai && st.cfg.ai.detail == Detail::Rings).then(|| s.detail.clone());
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
            DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => None,
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::DeskFolders => Some(("AI 项目与对话".into(), Act::Toggle(What::Widget(Island::DeskFolders)))),
        Island::DeskIme => Some(("输入法切换".into(), Act::Toggle(What::Widget(Island::DeskIme)))),
        Island::DeskHome => Some((st.desktop.label(st.monitor).into(), Act::ReturnDesktop)),
        Island::Status
        | Island::Apps
        | Island::Tray
        | Island::DeskAi
        | Island::DeskWork
        | Island::DeskChat
        | Island::DeskWeb
        | Island::DeskCloud
        | Island::DeskMedia
        | Island::DeskGames
        | Island::DeskCustom1
        | Island::DeskCustom2
        | Island::DeskCustom3
        | Island::DeskCustom4 => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.charging {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key && !crate::careydesk::clash_tray(t) && !smooth_core::dedicated::managed_tray(key)))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| {
            button_finish(ui, r.center(27., 27.));
            super::quick::tray_icon(ui, i, r.center(32.0, 32.0));
        });
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            button_finish(ui, r.center(30., 26.));
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return icon_island(f, st, ctx, Island::Apps),
        Island::Tray => return tray(f, st, ctx),
        Island::DeskAi
        | Island::DeskWork
        | Island::DeskChat
        | Island::DeskWeb
        | Island::DeskCloud
        | Island::DeskMedia
        | Island::DeskGames
        | Island::DeskCustom1
        | Island::DeskCustom2
        | Island::DeskCustom3
        | Island::DeskCustom4 => return icon_island(f, st, ctx, i),
        Island::DeskFolders => {
            f.gap(10.0);
            f.icon('\u{E8B7}', 14.0, c.accent);
            f.gap(6.0);
            f.text(&format!("AI {}", st.ai_folders.len()), 12.5, 600, c.text);
            f.gap(12.0);
            return;
        }
        Island::DeskIme => {
            f.gap(8.0);
            let mode_str = if st.ime.chinese { "中" } else { "英" };
            let shape_str = if st.ime.full_shape { "全" } else { "半" };
            let punct_str = if st.ime.cn_punct { "。" } else { "." };
            f.text(mode_str, 13.0, 700, if st.ime.chinese { c.accent } else { c.text });
            f.gap(4.0);
            f.text(&format!("{shape_str}·{punct_str}"), 11.5, 400, c.dim);
            if st.ime.caps_lock {
                f.gap(5.0);
                f.text("CAPS", 10.5, 700, c.warn);
            }
            f.gap(9.0);
            return;
        }
        Island::DeskHome => {
            let col = if st.desktop.armed() { c.warn } else { c.accent.mix(c.text, 0.34) };
            f.gap(16.0);
            f.icon(g::SCREEN, 15.0, col);
            f.gap(7.0);
            f.text(st.desktop.label(ctx.monitor), 13.5, 600, col);
            f.gap(16.0);
            return;
        }
        Island::Status => {
            // All status bar icons & text share a unified wallpaper-sampled color (`c.accent` mixed gently with text for legibility)
            let compact = ctx.w < 880.0;
            let status_fg = c.accent.mix(c.text, 0.60);
            let status_sub = c.accent.mix(c.text, 0.52).alpha(0.88);
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let clash = matches!(act, Act::CareyClash);
                let power = matches!(act, Act::Toggle(What::Quick(Quick::Power)));
                let status_icon = power || clash || matches!(act, Act::Toggle(What::Quick(Quick::Wifi | Quick::Sound)));
                let from = f.x;
                let pad = if compact { 4.0 } else { 8.0 };
                if f.h == PILL_H && (st.cfg.bar.icon_style == IconStyle::Tactile3D || (st.cfg.bar.icon_style == IconStyle::Jelly3D && label != "工具与剪贴板")) {
                    if let Some(ui) = &mut f.ui {
                        let mut measure = Flow { ui: None, sh: f.sh, c, x: 0., h: f.h };
                        draw(&mut measure);
                        let w = measure.x + pad * 2.;
                        let cell = rect(from, 0., w, f.h);
                        if status_icon && st.cfg.bar.icon_style == IconStyle::Tactile3D {
                            // The network slot can also contain microphone/camera indicators.
                            let d = (17. + 2. * pad - 1.).min(26.);
                            tactile3d::draw_recessed_well(ui.p, cell.center(d, d).offset((measure.x - 17.) * if power { -0.5 } else { 0.5 }, 0.), st.material());
                        } else {
                            button_finish(ui, cell.center(w - 3., 26.));
                        }
                    }
                }
                f.gap(pad);
                draw(f);
                f.gap(pad);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 8.0, act);
                    s.alt = if power { Act::Url("ms-settings:powersleep".into()) } else { Act::Open(What::Menu(if clash { Menu::Clash } else { Menu::Bar })) };
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, status_fg);
                    if compact {
                        return;
                    }
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, status_fg);
                });
            }
            if let Some(b) = &st.battery {
                chunk(f, tr("Power"), format!("{}%", b.percent), Act::Toggle(What::Quick(Quick::Power)), &mut |f| {
                    let ink = if b.charging {
                        rgb(0x20aa73)
                    } else if b.percent <= 10 && !b.plugged {
                        c.bad
                    } else {
                        status_fg
                    };
                    if st.cfg.bar.icon_style == IconStyle::Tactile3D {
                        f.add(17., |ui, r| {
                            let body = r.center(14., 9.).offset(-1., 0.);
                            ui.p.stroke(body.offset(0., 0.7), 2., 1., Color::WHITE.alpha(0.55));
                            ui.p.stroke(body, 2., 1.2, status_fg);
                            ui.p.fill(rect(body.right() + 1., r.cy() - 2., 1.6, 4.), 0.8, status_fg);
                            let mut level = body.inset(1.4, 1.4);
                            level.w *= b.percent as f32 / 100.;
                            if level.w > 0. {
                                ui.p.fill_gradient(level, 1., &[(0., ink.mix(Color::WHITE, 0.32)), (1., ink)], false);
                            }
                            if b.charging {
                                for (a, z) in [((1., -5.), (-2., 0.)), ((-2., 0.), (2., 0.)), ((2., 0.), (-1., 5.))] {
                                    ui.p.line((body.cx() + a.0, r.cy() + a.1), (body.cx() + z.0, r.cy() + z.1), 1.7, ui.c.text);
                                }
                            }
                        });
                    } else {
                        f.icon(battery_glyph(b), 17., ink);
                    }
                    if !compact {
                        f.gap(7.);
                        f.sized(&format!("{}%", b.percent), "100%", 12.5, 500, status_sub);
                    }
                });
            }
            // Quick settings hosts the full tray even when no icons have been pinned.
            {
                chunk(f, tr("In the background"), tr("Quick settings").into(), Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                    f.icon(g::UP, 12.0, status_fg);
                });
            }
            // Live foreground IME chunk (click to open IME control panel above)
            let ime_label = if st.ime.chinese { "中文输入" } else { "英文输入" };
            chunk(f, "输入法状态与切换", ime_label.into(), Act::Toggle(What::Widget(Island::DeskIme)), &mut |f| {
                let mode_str = if st.ime.chinese { "中" } else { "英" };
                let shape_str = if st.ime.full_shape { "全" } else { "半" };
                let punct_str = if st.ime.cn_punct { "。" } else { "." };
                f.text(mode_str, 13.0, 700, status_fg);
                if compact {
                    return;
                }
                f.gap(3.0);
                // Opening a menu can change the foreground IME. Keep the dock stationary.
                f.sized(&format!("{shape_str}{punct_str}"), "半。", 11.5, 500, status_sub);
                if st.ime.caps_lock {
                    f.gap(4.0);
                    f.text("大写", 10.5, 700, status_fg);
                }
            });
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Network"), now, Act::Toggle(What::Quick(Quick::Wifi)), &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, status_fg);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, status_fg);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { status_fg } else { status_sub });
            });
            chunk(f, "CareyClash", "打开/收起 CareyClash".into(), Act::CareyClash, &mut |f| {
                f.add(17., |ui, r| {
                    // A crisp open C with the logo's warm and cool strokes, at the same cap height as Sound.
                    let badge = r.center(15., 15.);
                    ui.out.clash_icon = Some(badge);
                    let (x, y) = (badge.cx(), badge.cy());
                    ui.p.arc(x, y, 5.7, 3.4, 0.36, 1.14, c.text);
                    for (from, to, color) in [(0.36, 0.59, 0x398bea), (0.59, 0.79, 0xe95346), (0.79, 1., 0xf9b732), (1., 1.14, 0x24b881)] {
                        ui.p.arc(x, y, 5.7, 1.9, from, to, smooth_core::color::rgb(color));
                    }
                });
            });
            chunk(f, tr("Sound"), percent(st.sound.volume), Act::Toggle(What::Quick(Quick::Sound)), &mut |f| {
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { status_sub } else { status_fg });
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            // Clicking Date & Clock restores Smooth's original Calendar/Schedule/Focus/Stash/Notifications panel!
            chunk(f, "工具与剪贴板", now, Act::Toggle(What::Home), &mut |f| {
                let date_str = if smooth_core::i18n::chinese() { format!("{} {}日", weekday_short(day.weekday()), day.d) } else { format!("{} {}", weekday_short(day.weekday()), day.d) };
                if !compact {
                    f.text(&date_str, 13.0, 500, status_sub);
                    f.gap(7.0);
                }
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, status_fg);
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), "88%", 13.0, 600, c.text);
                }
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

pub fn tasks(st: &State, monitor: isize) -> Vec<smooth_core::tasks::Task> {
    grouped(st, monitor).into_iter().map(|(t, _)| t).collect()
}

// A running T3 owns the button even when its pinned launcher has a different ID.
fn grouped(st: &State, monitor: isize) -> Vec<(smooth_core::tasks::Task, usize)> {
    use crate::drawer;
    if st.minimal(monitor) {
        return st.tasks_on(monitor).into_iter().map(|t| (t, 0)).collect();
    }
    let names = drawer::groups(st);
    let mut rows = Vec::new();
    let mut t3 = None;
    for task in st.tasks_on(monitor) {
        if crate::dock::file_task(st, &task.id) || crate::careydesk::is_clash(st, &task.id) || drawer::dock_locked(st, &task.id) {
            continue;
        }
        let Some(auto) = drawer::identity(st, &task.id) else { continue };
        let k = if st.cfg.bar.group_apps {
            let Some(key) = drawer::placement(st, &names, &task.id, auto) else { continue };
            key
        } else {
            (0, 0, 0)
        };
        if auto == (Island::DeskAi, 0) {
            if let Some((pos, running)) = t3 {
                if running || task.windows.is_empty() {
                    continue;
                }
                rows.remove(pos);
            }
            t3 = Some((rows.len(), !task.windows.is_empty()));
        }
        rows.push((task, k));
    }
    rows.sort_by_key(|(t, k)| (*k, !t.pinned));
    rows.into_iter().map(|(t, k)| (t, k.0)).collect()
}

pub fn icon_width(st: &State) -> f32 {
    st.cfg.bar.icon_size + if st.cfg.bar.icon_style != IconStyle::Classic { 8. } else { 0. }
}

/// The same logical pixels on both sides of a media state change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerSlot {
    pub area: Rect,
    pub lyrics: Rect,
    pub controls: [Rect; 4],
}
impl PlayerSlot {
    pub fn new(area: Rect) -> Self {
        let mut lyrics = area.inset(4.0, 4.0);
        let width = (lyrics.w * 0.52).min(112.0);
        let row = lyrics.cut_right(width);
        let controls = std::array::from_fn(|i| rect(row.x + i as f32 * width / 4.0, row.y, width / 4.0, row.h));
        Self { area, lyrics, controls }
    }
}
fn button_finish(ui: &Ui, r: Rect) {
    match ui.st.cfg.bar.icon_style {
        IconStyle::Tactile3D => tactile3d::draw_tactile_pill(ui.p, r, ui.st.material()),
        IconStyle::Jelly3D => micro(ui.p, ui.c, r),
        IconStyle::Classic => {}
    }
}

const MEDIA_KEY: &str = "dock:caption";
fn caption(ui: &mut Ui, r: Rect, text: &str, size: f32, fade: f32, playing: bool) {
    let st = ui.st;
    let timer = st.timer.as_ref().filter(|t| t.paused.is_none());
    let (kind, text, active) = if st.sync.busy {
        (Sculpture::InfinityTrackBeads, "正在同步".to_string(), true)
    } else if let Some(t) = timer {
        (Sculpture::NewtonsCradle, countdown(t.left().as_secs_f32().ceil() as i64), true)
    } else if let Some(percent) = st.video_progress.filter(|_| !playing) {
        (Sculpture::InfinityTrackBeads, format!("加载中 {percent}%"), true)
    } else {
        (Sculpture::LavenderTrefoilKnot, text.to_string(), playing)
    };
    let content = Content::Caption { kind, text, size, fade, playing: active };
    ui.out.sprites.push(Sprite { key: MEDIA_KEY.into(), r, draw: Drawn::Tactile(tactile3d::Tile(st.material(), content)), magnify: false });
}
fn music_mark(ui: &Ui, r: Rect, playing: bool) {
    let a = r.center(29., 29.);
    micro(ui.p, ui.c, a);
    if let Some((_, cover, _)) = ui.st.cover.as_ref().filter(|_| playing) {
        ui.p.image(cover, a.inset(2., 2.), 8., 1.);
        ui.p.stroke(a.inset(2., 2.), 8., 0.9, Color::WHITE.alpha(0.48));
    } else {
        ui.p.icon('\u{E8D6}', a, 16., ui.c.text);
    }
}

fn player(ui: &mut Ui, r: Rect) {
    use smooth_platform::media::Cmd;
    let (st, c) = (ui.st, ui.c);
    let tactile = st.cfg.bar.icon_style == IconStyle::Tactile3D;
    ui.p.clip(r);
    let mut r = r;
    let note = r.cut_right(28.).inset(1., 11.);
    let mut slot = PlayerSlot::new(r);
    let label = greeting(st);
    let button = ui.spot(r, &label, 12.0, Act::Music);
    button.alt = Act::Open(What::Menu(Menu::Music));
    if let Some(t) = st.toast.as_ref().filter(|t| t.until > std::time::Instant::now() && (!st.cfg.alerts_in_top_island() || t.note.id == 0)) {
        if let To::Output(path) = &t.to {
            button.act = Act::Url(path.clone());
        }
        if !t.note.body.is_empty() {
            button.tip = Some(t.note.body.clone());
        }
        ui.center(&t.note.title, r, 13.0, 600, c.text);
    } else if !st.cfg.alerts_in_top_island() && st.volume_until.is_some_and(|v| v > std::time::Instant::now()) {
        let v = if st.sound.muted { 0.0 } else { st.sound.volume };
        ui.center(&format!("{}  {}", tr("Volume"), percent(v)), r, 13.0, 600, c.text);
    } else if let Some(code) = st.code.as_ref().filter(|k| !st.cfg.alerts_in_top_island() && k.until > std::time::Instant::now()) {
        button.act = Act::CopyCode;
        ui.center(&spaced(&code.digits), r, 15.0, 600, c.text);
    } else if let Some(t) = st.track.as_ref().filter(|t| t.playing || st.dock_paused) {
        let line = st.current_lyric_line().map(|l| l.text.as_str()).filter(|s| !s.is_empty()).unwrap_or(&t.title);
        button.act = Act::Toggle(What::Player { fullscreen: false });
        button.tip = Some(line.to_owned());
        if tactile {
            button.pic = Some(MEDIA_KEY.into());
            caption(ui, slot.lyrics, line.lines().next().unwrap_or(""), 12.5, 1., t.playing);
        } else {
            let line = line.lines().next().unwrap_or("");
            if st.cfg.bar.icon_style == IconStyle::Jelly3D && slot.lyrics.w > 75. {
                music_mark(ui, slot.lyrics.cut_left(34.), true);
            }
            let text = if ui.p.measure(line, 12.5, 500) > slot.lyrics.w {
                let chars: Vec<_> = line.char_indices().map(|(i, _)| i).collect();
                let n = chars.partition_point(|i| ui.p.measure(&line[..*i], 12.5, 500) + ui.p.measure("…", 12.5, 500) <= slot.lyrics.w);
                format!("{}…", &line[..chars[n.saturating_sub(1)]])
            } else {
                line.into()
            };
            ui.p.clip(slot.lyrics);
            ui.center(&text, slot.lyrics, 12.5, 500, c.text);
            ui.p.unclip();
        }
        for (a, (icon, title, command)) in slot.controls.into_iter().zip([
            (g::PREV, "上一首", Cmd::Prev),
            (if t.playing { g::PAUSE } else { g::PLAY }, if t.playing { "暂停" } else { "播放" }, Cmd::Toggle),
            (g::SPEED, "切换倍速", Cmd::Speed),
            (g::NEXT, "下一首", Cmd::Next),
        ]) {
            button_finish(ui, a.center(a.w - 2., a.w.min(26.)));
            if command == Cmd::Speed && a.w >= 24. {
                ui.center(&format!("{}×", t.rate), a, 9.5, 600, c.text);
            } else {
                ui.p.icon(icon, a, 13.0f32.min(a.w), c.text);
            }
            let s = ui.spot(a, title, 6.0, Act::Media(command));
            s.alt = Act::Open(What::Menu(Menu::Music));
            if tactile {
                s.pic = Some(MEDIA_KEY.into());
            }
        }
    } else {
        let fade = st.greeting_since.map_or(1., |t| (t.elapsed().as_secs_f32() / 0.18).min(1.));
        if tactile {
            button.pic = Some(MEDIA_KEY.into());
            let pad = tactile3d::CAPTION_MARK + tactile3d::CAPTION_GAP + 5.;
            let room = r.w - 4. - pad;
            let width = ui.p.measure(&label, 14., 600).ceil();
            let size = (14. * room / width.max(1.)).clamp(8., 14.);
            let w = if st.sync.busy || st.timer.as_ref().is_some_and(|t| t.paused.is_none()) || st.video_progress.is_some() { 140. } else { width.min(room) + pad };
            caption(ui, r.center(w, 38.), &label, size, fade, false);
        } else {
            let mut line = r;
            if st.cfg.bar.icon_style == IconStyle::Jelly3D && r.w > 120. {
                line = r.center((ui.p.measure(&label, 14., 600) + 38.).min(r.w), r.h);
                music_mark(ui, line.cut_left(36.), false);
            }
            ui.center(&label, line, 14.0, 600, c.text.alpha(fade));
        }
    }
    button_finish(ui, note.center(26., 26.));
    ui.p.icon('\u{E8D6}', note, 15., c.accent);
    ui.spot(note, "切换默认音乐播放器", 12., Act::Open(What::Menu(Menu::Players))).alt = Act::Open(What::Menu(Menu::Music));
    ui.p.unclip();
}

fn separator(ui: &Ui, gap: Rect) -> Rect {
    let line = gap.center(1. / ui.p.scale, 23.);
    ui.p.fill(line, 0., ui.c.text.alpha(0.54));
    line
}

const SPLIT: f32 = 12.;
fn split(f: &mut Flow) {
    f.add(SPLIT, |ui, gap| {
        separator(ui, gap);
    });
}

/// One flow and one glass surface. Measurement and painting use identical slots.
fn dock(st: &State, sh: &Shared, ctx: Ctx, ui: Option<&mut Ui>) -> f32 {
    let mut f = Flow { ui, sh, c: tactile3d::palette(st.material()), x: 10.0, h: PILL_H };
    let mini = st.minimal(ctx.monitor);
    let narrow = ctx.w < 635.;
    if mini || narrow {
        f.x = 5.;
    }
    let status = if mini || narrow { 0. } else { size(st, sh, ctx, Island::Status).0 };
    let tray_w = if !mini && ctx.w >= 1100.0 { size(st, sh, ctx, Island::Tray).0 } else { 0.0 };
    let side = if ctx.w < 680. {
        23.
    } else if ctx.w < 900. {
        28.
    } else {
        36.
    };
    let fixed = 10.0 + side * 6.0 + 3. * SPLIT + tray_w + status + 38.0;
    // Nine full-width glyphs, recessed mark, note and padding. Reserve the same
    // space for playback so a track change never moves the drawer.
    let minimum = (ctx.w - fixed - 32.0 - 2.0 * crate::layout::MARGIN).clamp(148.0, 172.0);
    let slot = (ctx.w - fixed - 110.0).clamp(minimum, 278.0);
    if !mini {
        if !narrow {
            f.add(slot, player);
            split(&mut f);
        }
        for (label, act, menu) in [
            ("App 抽屉", Act::Drawer, Menu::Bar),
            ("一键布局", Act::Arrange(crate::arrange::Action::Toggle), Menu::Layout),
            ("搜索", Act::Toggle(What::Search), Menu::Bar),
            ("CareyFiles", Act::Files, Menu::Files),
            ("云端硬盘", Act::Open(What::Menu(Menu::Cloud)), Menu::Cloud),
            ("回收站", Act::Url("shell:RecycleBinFolder".into()), Menu::Bin),
        ] {
            if ctx.w < 360. && matches!(act, Act::Url(_) | Act::Open(_)) {
                continue;
            }
            f.add(side, |ui, r| {
                let a = r.inset(1.0, 7.0);
                if matches!(act, Act::Files) && crate::dock::has_folders(st) {
                    ui.p.circle(r.cx(), r.bottom() - 4., 2.4, ui.c.accent);
                }
                let s = ui.spot(a, label, 9.0, act);
                s.alt = Act::Open(What::Menu(menu));
                if st.cfg.bar.icon_style == IconStyle::Tactile3D || label == "云端硬盘" {
                    let kind = match label {
                        "App 抽屉" => Sculpture::CubeMatrix3x3,
                        "一键布局" => Sculpture::StackedGlassDiscs,
                        "搜索" => Sculpture::OrbitRingPearl,
                        "CareyFiles" => Sculpture::FacetedOctahedronGold,
                        "云端硬盘" => Sculpture::CloudOrbit,
                        _ => Sculpture::LiquidMercuryBlobs,
                    };
                    let key = format!("tool:{label}");
                    s.pic = Some(key.clone());
                    let d = side - 2.;
                    let area = r.center(d, d);
                    if kind == Sculpture::StackedGlassDiscs && st.arrangement.active_on(ctx.monitor) {
                        ui.p.fill(r.center(10., 2.).offset(0., 21.), 1., ui.c.accent);
                    }
                    let draw = Drawn::Tactile(tactile3d::Tile(st.material(), Content::Tool(kind, kind == Sculpture::LiquidMercuryBlobs && st.bin.count > 0)));
                    ui.out.sprites.push(Sprite { key, r: area, draw, magnify: false });
                    return;
                }
                if st.cfg.bar.icon_style == IconStyle::Jelly3D {
                    let tool = match label {
                        "App 抽屉" => Tool::Drawer,
                        "一键布局" => Tool::Layout(st.arrangement.active_on(ctx.monitor)),
                        "搜索" => Tool::Search,
                        "CareyFiles" => Tool::Files,
                        _ => Tool::Bin(st.bin.count > 0),
                    };
                    let key = format!("tool:{label}");
                    s.pic = Some(key.clone());
                    let size = side - 5.;
                    let tile = Tile::tool(ui, tool, size);
                    ui.out.sprites.push(Sprite { key, r: r.center(size + 10., size + 10.).offset(0., -1.), draw: Drawn::Jelly(tile), magnify: false });
                    return;
                }
                let ink = ui.c.text;
                match label {
                    "App 抽屉" => {
                        for i in 0..9 {
                            ui.p.fill(rect(r.cx() - 8.5 + (i % 3) as f32 * 6.5, r.cy() - 8.5 + (i / 3) as f32 * 6.5, 4.0, 4.0), 1.1, ink);
                        }
                    }
                    "一键布局" => {
                        let active = st.arrangement.active_on(ctx.monitor);
                        let color = if active { ui.c.accent } else { ink };
                        if active {
                            ui.p.fill(a, 9., color.alpha(0.18));
                        }
                        let mut grid = a.center(19., 16.);
                        ui.p.stroke(grid, 3., 1.45, color);
                        grid.cut_left(9.);
                        ui.p.fill(grid.cut_left(1.4), 0., color);
                        ui.p.fill(grid.center(grid.w, 1.4), 0., color);
                    }
                    "搜索" => ui.p.icon(g::SEARCH, a, 18.0, ink),
                    "CareyFiles" => ui.p.icon(g::FOLDER, a, 20.0, ui.c.accent),
                    _ => {
                        ui.p.icon(g::DELETE, a, 19.0, ink);
                        if st.bin.count > 0 {
                            ui.p.fill(r.center(9.0, 8.0).offset(0.0, 3.0), 1.0, ui.c.accent);
                        }
                    }
                }
            });
        }
    }
    let rows = grouped(st, ctx.monitor);
    if !mini && ctx.apps > 0 && !rows.is_empty() {
        split(&mut f);
    }
    icon_row(&mut f, st, ctx, Island::Apps, &rows);
    if ctx.apps < rows.len() {
        f.add(32.0, |ui, r| {
            button_finish(ui, r.center(28., 28.));
            ui.icon_button(r.center(30.0, 32.0), g::MORE, "更多应用", Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    if !mini || !rows.is_empty() {
        split(&mut f);
    }
    if mini || narrow {
        let day = Date::of(st.now);
        let clock = format!("{:02}/{:02}  {}", day.m, day.d, st.clock(minutes(st.now)));
        let w = sh.measure(&clock, 12.5, 600, None).0.ceil() + 18.;
        f.add(w, |ui, r| {
            button_finish(ui, r.inset(1., 9.));
            ui.text(&clock, r.inset(9., 0.), 12.5, 600, ui.c.text);
            ui.spot(r.inset(1., 6.), "日期与时间", 9., Act::Toggle(What::Home));
        });
    } else {
        if tray_w > 0.0 {
            tray(&mut f, st, ctx);
        }
        island(&mut f, st, ctx, Island::Status);
    }
    f.add(30.0, |ui, r| {
        ui.spot(r.inset(0.0, 6.0), st.desktop.label(ctx.monitor), 9.0, Act::ReturnDesktop);
        button_finish(ui, r.center(27., 26.));
        ui.p.icon(g::SCREEN, r, 15.0, ui.c.text);
    });
    (f.x + 8.0).ceil()
}

fn icon_island(f: &mut Flow, st: &State, ctx: Ctx, kind: Island) {
    let tasks = if kind == Island::Apps { grouped(st, ctx.monitor) } else { vec![] };
    icon_row(f, st, ctx, kind, &tasks);
}

fn icon_row(f: &mut Flow, st: &State, ctx: Ctx, kind: Island, tasks: &[(smooth_core::tasks::Task, usize)]) {
    let c = f.c;
    let icon = if kind == Island::Apps { icon_width(st) } else { st.cfg.bar.icon_size };
    let edge_pad = if kind == Island::Apps { 0. } else { 4. };
    let items =
        if kind == Island::Apps { tasks.iter().take(ctx.apps).map(|(t, _)| crate::careydesk::DockItem::App(t.id.clone())).collect() } else { crate::careydesk::island_items(st, ctx.monitor, kind) };
    if items.is_empty() {
        return;
    }

    f.gap(edge_pad);
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            // The rule occupies the existing gap, without changing the icon pitch.
            let boundary = kind == Island::Apps && st.cfg.bar.group_apps && tasks[idx - 1].1 != tasks[idx].1;
            f.add(12., |ui, gap| {
                if boundary {
                    let _line = separator(ui, gap);
                    #[cfg(test)]
                    ui.out.group_rules.push(_line);
                }
            });
        }
        match item {
            crate::careydesk::DockItem::App(id) => {
                let id = id.clone();
                f.add(icon, |ui, r| {
                    let name = st.app_name(&id);
                    let wins = st.windows_on(&id, ctx.monitor);
                    let on = wins.iter().any(|w| w.hwnd == st.active);
                    let alert = wins.iter().any(|w| st.attention.contains(&w.hwnd));
                    let hit_r = r.center(r.w + 8., (icon + 6.).max(34.));
                    let s = ui.spot(hit_r, &name, 7.0, Act::App(id.clone()));
                    s.alt = Act::Open(What::Menu(Menu::App(id.clone())));
                    s.tip = Some(super::dock_tip::application(st, &id));
                    s.drag = (kind == Island::Apps).then(|| id.clone());
                    s.pic = Some(id.clone());
                    let ir = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
                    let key = st.cfg.bar.icons.get(&id).unwrap_or(&id);
                    let jelly = kind == Island::Apps && st.cfg.bar.icon_style == IconStyle::Jelly3D;
                    if kind == Island::Apps && st.cfg.bar.icon_style == IconStyle::Tactile3D {
                        let content = Content::App(AppIcon(st.icon(key)), name, st.badge(&id));
                        let draw = Drawn::Tactile(tactile3d::Tile(st.material(), content));
                        ui.out.sprites.push(Sprite { key: id.clone(), r: ir.inset(-4., -4.), draw, magnify: true });
                    } else if jelly {
                        let tile = Tile::app(ui, key, &name, icon, st.badge(&id));
                        ui.out.sprites.push(Sprite { key: id.clone(), r: ir.inset(-5., -5.), draw: Drawn::Jelly(tile), magnify: true });
                    } else {
                        let draw = match ui.st.icon(key) {
                            Some(b) => Drawn::Icon(b, 1.0),
                            None => Drawn::Letter(name),
                        };
                        ui.out.sprites.push(Sprite { key: id.clone(), r: ir, draw, magnify: true });
                        if let Some(value) = st.badge(&id) {
                            let (w, h) = match value.len() {
                                0 => (9., 9.),
                                1 => (16., 16.),
                                2 => (20., 16.),
                                _ => (26., 16.),
                            };
                            ui.out.sprites.push(Sprite { key: format!("badge:{id}"), r: rect(ir.x - 4., (ir.y - 5.).max(1.), w, h), draw: Drawn::Badge(value), magnify: false });
                        }
                    }
                    if !wins.is_empty() {
                        let w = if on {
                            14.0
                        } else if wins.len() > 1 {
                            8.0
                        } else {
                            4.0
                        };
                        let col = if alert {
                            c.warn
                        } else if on {
                            c.accent
                        } else {
                            c.faint
                        };
                        ui.out.sprites.push(Sprite { key: format!("dot:{id}"), r: rect(r.cx() - w / 2.0, r.bottom() - 5.5, w, 3.0), draw: Drawn::Dot(col), magnify: false });
                    }
                });
            }
            crate::careydesk::DockItem::AiUsage => {
                f.add(icon, |ui, r| {
                    let hit_r = rect(r.x - 4.0, (r.h - 34.0) / 2.0, r.w + 8.0, 34.0);
                    let ai_detail = detail(st, Island::Ai);
                    let s = ui.spot(hit_r, "AI 额度用量", 7.0, Act::Toggle(What::Widget(Island::Ai)));
                    s.alt = Act::Open(What::Settings(Page::Ai));
                    s.detail = ai_detail.clone();
                    s.tip = Some(if ai_detail.is_empty() { "AI 额度用量".into() } else { format!("AI 用量 · {ai_detail}") });
                    s.pic = Some(crate::careydesk::ICON_USAGE.into());
                    let ir = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
                    let draw = match ui.st.icon(crate::careydesk::ICON_USAGE) {
                        Some(b) => Drawn::Icon(b, 1.0),
                        None => Drawn::UsageRing(
                            on_bar(st)
                                .take(3)
                                .map(|(_, w)| {
                                    let v = w.used / 100.0;
                                    (v, load_color(&c, v), load_track(&c, v))
                                })
                                .collect(),
                        ),
                    };
                    ui.out.sprites.push(Sprite { key: crate::careydesk::ICON_USAGE.into(), r: ir, draw, magnify: true });
                });
            }
        }
    }
    f.gap(edge_pad);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let name = if st.field == Some(Field::Name) { st.draft(Field::Name) } else { &st.cfg.general.name };
    greeting_at(st.now, name)
}

fn greeting_at(now: i64, name: &str) -> String {
    let hello = match minutes(now) / 60 {
        0..=4 if smooth_core::i18n::chinese() => "凌晨好",
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        _ => tr("Good evening"),
    };
    // An empty local preference must not expose the Windows account name.
    let name = name.trim();
    if name.is_empty() {
        hello.into()
    } else if smooth_core::i18n::chinese() {
        format!("{hello}，{name}")
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => f.add(278.0, player),
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you", ["agent czeka na Ciebie", "agenci czekają na Ciebie", "agentów czeka na Ciebie"]),
                _ => plural(n, "agent at work", "agents at work", ["agent pracuje", "agenci pracują", "agentów pracuje"]),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, to, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                if let To::Output(path) = to {
                    ui.spot(r, "打开转换结果", 8.0, Act::Url(path.clone()));
                }
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            if let To::Output(path) = to {
                f.add(30.0, |ui, r| {
                    ui.icon_button(r.center(28.0, 28.0), g::FOLDER, "打开所在目录", Act::Reveal(path.clone()));
                });
            }
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn greetings_use_only_the_supplied_name() {
        for (hour, hello) in [(0, "凌晨好"), (4, "凌晨好"), (5, "早上好"), (11, "早上好"), (12, "下午好"), (17, "下午好"), (18, "晚上好"), (23, "晚上好")] {
            assert_eq!(super::greeting_at(hour * 3600, " 小明 "), format!("{hello}，小明"));
            for blank in ["", " 　"] {
                assert_eq!(super::greeting_at(hour * 3600, blank), hello);
            }
        }
    }

    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
