//! Menu bar and island are separate glass surfaces. Only the controls intercept input.
use super::{bar, home, welcome};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::rgb;
use smooth_core::config::{Island, IslandStyle};
use smooth_core::date::{countdown, minutes};
use smooth_core::{rect, Rect};
use std::rc::Rc;
use std::time::Instant;

pub const HEIGHT: f32 = 32.0;
pub const NOTCH_RADIUS: f32 = 12.0;

pub fn enabled(st: &State, monitor: isize) -> bool {
    st.cfg.top_bar.enabled && (monitor == st.main || st.cfg.top_bar.all_screens)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Code,
    Toast,
    Agents,
    Timer,
    Volume,
    Media,
    Idle,
}

pub fn content(st: &State) -> Content {
    if st.cfg.alerts_in_top_island() {
        let now = Instant::now();
        if st.code.as_ref().is_some_and(|k| k.until > now) {
            return Content::Code;
        }
        if st.toast.as_ref().is_some_and(|t| t.until > now) {
            return Content::Toast;
        }
        if !st.busy_agents().is_empty() {
            return Content::Agents;
        }
        if st.timer.is_some() {
            return Content::Timer;
        }
        if st.volume_until.is_some_and(|t| t > now) {
            return Content::Volume;
        }
    }
    if st.track.is_some() {
        Content::Media
    } else {
        Content::Idle
    }
}

// A different line gets the composited page cross-fade, never a per-frame animation.
pub fn island_key(st: &State) -> String {
    match content(st) {
        Content::Media if st.cfg.top_bar.island_lyrics => format!("media-{}-{:?}", st.lyrics_key, st.lyric_index()),
        Content::Toast => format!("toast-{:?}", st.toast.as_ref().map(|t| t.note.id)),
        other => format!("{other:?}"),
    }
}

// Keep side controls stationary while the island expands for a notification.
fn max_width(width: f32) -> f32 {
    388.0_f32.min((width - 480.0).max(width * 0.32))
}

pub fn island_rect(st: &State, width: f32) -> Rect {
    let kind = content(st);
    let preferred: f32 = match kind {
        Content::Idle => 76.0,
        Content::Timer | Content::Volume => 154.0,
        Content::Code => 176.0,
        Content::Agents => 268.0,
        Content::Media => 324.0,
        Content::Toast => 388.0,
    };
    let w = preferred.min(max_width(width));
    let x = (width - w) / 2.0;
    let h = if kind == Content::Idle { 24.0 } else { 28.0 };
    match st.cfg.top_bar.island_style {
        IslandStyle::Floating => rect(x, 4.0, w, h),
        // Clip the two upper corners at the monitor edge.
        IslandStyle::Notch => rect(x, -NOTCH_RADIUS, w, h + 4.0 + NOTCH_RADIUS),
    }
}

fn foreground(st: &State) -> String {
    st.wins.iter().find(|w| w.hwnd == st.active && !w.minimized).map(|w| st.app_name(st.owner.get(&w.hwnd).unwrap_or(&w.exe))).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "桌面".into())
}

fn privacy(ui: &mut Ui, r: Rect, label: &str, programs: &[String], color: u32) {
    let names = programs.iter().map(|s| s.rsplit(['\\', '/']).next().unwrap_or(s)).collect::<Vec<_>>().join("、");
    ui.p.circle(r.cx(), r.cy(), 5.5, rgb(color).alpha(0.18));
    ui.p.circle(r.cx(), r.cy(), 3.5, rgb(color));
    let spot = ui.spot(r, label, 6.0, Act::Toggle(What::Quick(Quick::Main)));
    spot.tip = Some(format!("{label} · {names}"));
    spot.detail = names;
}

pub fn draw(ui: &mut Ui) {
    let (st, c, mut area) = (ui.st, ui.c, ui.p.area());
    let cfg = &st.cfg.top_bar;
    let fg = c.accent.mix(c.text, 0.80);
    let logo = area.cut_left(42.0);
    welcome::mark(ui, logo.center(18.0, 18.0));
    ui.spot(logo, "CareyDesk", 7.0, Act::Toggle(What::TopMenu));
    let mid = ui.p.area().cx();
    let guard = if cfg.island_enabled { max_width(ui.ctx.w) / 2.0 + 8.0 } else { 0.0 };
    ui.text(&foreground(st), rect(area.x, 0.0, (mid - guard - area.x).max(0.0), HEIGHT), 13.0, 600, fg);
    let mut right = rect(mid + guard, 0.0, (mid - guard).max(0.0), HEIGHT);
    if cfg.show_desktop_corner {
        let edge = right.cut_right(13.0);
        ui.p.fill(rect(edge.x, 8.0, 1.0, 16.0), 0.5, c.line);
        ui.spot(edge, st.desktop.label(), 3.0, Act::ToggleShowDesktop).tip = Some(st.desktop.label().into());
    }
    let camera = cfg.privacy_dots && !st.in_use.camera.is_empty();
    let mic = cfg.privacy_dots && !st.in_use.microphone.is_empty();
    let dots = 16.0 * (u8::from(camera) + u8::from(mic)) as f32;
    let wide = right.w - dots >= 270.0;
    let date = st.today();
    let clock = st.clock(minutes(st.now));
    let time = if wide { format!("{}/{}   {clock}", date.m, date.d) } else { clock };
    let r = right.cut_right((right.w - dots).max(0.0).min(if wide { 124.0 } else { 68.0 }));
    ui.center(&time, r, 13.0, 600, fg);
    ui.spot(r, "日历与通知", 7.0, Act::Toggle(What::Home));
    if right.w - dots >= 36.0 {
        let n = if right.w - dots < 60.0 {
            1
        } else if st.battery.is_some() && right.w - dots >= 84.0 {
            3
        } else {
            2
        };
        let r = right.cut_right(10.0 + n as f32 * 23.0);
        let mut icons = r.inset(5.0, 0.0);
        if n >= 2 {
            ui.p.icon(bar::net_glyph(st), icons.cut_left(23.0), 14.0, if st.net.online { fg } else { c.dim });
        }
        ui.p.icon(bar::volume_glyph(st), icons.cut_left(23.0), 14.0, fg);
        if let Some(b) = st.battery.as_ref().filter(|_| n == 3) {
            ui.p.icon(bar::battery_glyph(b), icons, 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { fg });
        }
        ui.spot(r, "控制中心", 7.0, Act::Toggle(What::Quick(Quick::Main))).detail = format!("{} · {}", st.net.name, bar::percent(st.sound.volume));
    }
    if let Some(w) = st.weather.as_ref().filter(|_| right.w - dots >= 118.0 + if cfg.show_search { 32.0 } else { 0.0 }) {
        let r = right.cut_right(70.0);
        ui.center(&format!("{} {}", bar::sky_glyph(w.sky, w.day), bar::degrees(st, w.temp)), r, 13.0, 500, fg);
        ui.spot(r, "天气", 7.0, Act::Toggle(What::Weather));
    }
    if cfg.show_search && right.w - dots >= 80.0 {
        ui.icon_button(right.cut_right(32.0), g::SEARCH, "搜索", Act::Toggle(What::Start));
    }
    if right.w - dots >= 48.0 {
        let r = right.cut_right(48.0);
        let lang = if st.ime.chinese { "中" } else { "英" };
        let shape = if st.ime.full_shape { "全" } else { "半" };
        ui.center(&format!("{lang} {shape}"), r, 12.5, 600, fg);
        ui.spot(r, "输入法", 7.0, Act::Toggle(What::Widget(Island::DeskIme)));
    }
    if mic {
        privacy(ui, right.cut_right(16.0), "麦克风使用中", &st.in_use.microphone, 0xff972e);
    }
    if camera {
        privacy(ui, right.cut_right(16.0), "摄像头使用中", &st.in_use.camera, 0x2acb76);
    }
}

pub fn island(ui: &mut Ui) {
    let (st, c, mut a) = (ui.st, ui.c, ui.p.area());
    if st.cfg.top_bar.island_style == IslandStyle::Notch {
        a.cut_top(NOTCH_RADIUS);
    }
    let mut row = a.inset(8.0, 0.0);
    let (label, action) = match content(st) {
        Content::Code => {
            let Some(k) = &st.code else { return };
            ui.p.icon(g::KEY, row.cut_left(24.0), 13.0, c.dim);
            ui.p.icon(if k.copied { g::CHECK } else { g::COPY }, row.cut_right(24.0), 13.0, if k.copied { c.good } else { c.dim });
            ui.center(&bar::spaced(&k.digits), row, 15.0, 650, c.text);
            ("验证码", Act::Toggle(What::Code))
        }
        Content::Toast => {
            let Some(t) = &st.toast else { return };
            let n = &t.note;
            let icon = row.cut_left(26.0);
            if !n.aumid.is_empty() || n.face.is_some() {
                ui.sender(n, icon.center(19.0, 19.0));
            } else {
                ui.p.icon(g::BELL, icon, 14.0, c.dim);
            }
            let close = row.cut_right(26.0);
            let title = if n.title.is_empty() { &n.app } else { &n.title };
            let text = if n.body.is_empty() { title.clone() } else { format!("{title} · {}", n.body.replace('\n', " ")) };
            ui.text(&text, row, 12.5, 550, c.text);
            let act = match &t.to {
                To::Sender => Act::NoteOpen(n.id),
                To::Thread(id) => Act::Agent(id.clone()),
                To::Update => Act::Open(What::Update),
            };
            ui.spot(a, "打开通知", 12.0, act);
            ui.icon_button(close, g::CLOSE, "关闭通知", Act::NoteDismiss(n.id));
            return;
        }
        Content::Agents => {
            let list = st.busy_agents();
            let Some(agent) = list.first() else { return };
            ui.p.icon(g::CODE, row.cut_left(26.0), 14.0, if agent.phase.waits() { c.warn } else { c.accent });
            ui.text(&format!("T3 · {}  {}", bar::doing(agent.phase), agent.title), row, 12.5, 550, c.text);
            ("查看 T3 任务", Act::Agent(agent.id.clone()))
        }
        Content::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            let ring = row.cut_left(26.0);
            ui.p.ring(ring.cx(), ring.cy(), 8.0, 2.0, left / t.total.max(1) as f32, c.accent, c.track);
            ui.p.icon(if t.paused.is_some() { g::PLAY } else { g::PAUSE }, row.cut_right(26.0), 13.0, c.text);
            ui.center(&countdown(left.ceil() as i64), row, 13.5, 600, c.text);
            ("暂停或继续计时", Act::TimerPause)
        }
        Content::Volume => {
            ui.p.icon(bar::volume_glyph(st), row.cut_left(26.0), 14.0, c.text);
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            ui.center(&bar::percent(v), row.cut_right(44.0), 12.5, 600, c.text);
            let mut track = row.center(row.w, 4.0);
            ui.p.fill(track, 2.0, c.track);
            ui.p.fill(track.cut_left(v * track.w), 2.0, c.accent);
            ("声音", Act::Toggle(What::Quick(Quick::Sound)))
        }
        Content::Media => {
            let Some(t) = &st.track else { return };
            let art = row.cut_left(26.0).center(20.0, 20.0);
            match &st.cover {
                Some(k) => ui.p.image(&k.1, art, 5.0, 1.0),
                None => ui.p.icon(g::HEADPHONES, art, 14.0, c.dim),
            }
            let play = row.cut_right(26.0);
            ui.p.icon(if t.playing { g::PLAY } else { g::PAUSE }, play, 12.0, c.accent.mix(c.text, 0.35));
            let line = st.current_lyric_line().filter(|_| st.cfg.top_bar.island_lyrics).and_then(|l| l.text.lines().next()).filter(|s| !s.is_empty());
            let text = line.map(str::to_owned).unwrap_or_else(|| if t.artist.is_empty() { t.title.clone() } else { format!("{} · {}", t.title, t.artist) });
            ui.center(&text, row, 13.0, 550, c.text);
            ("正在播放", Act::Toggle(What::IslandMedia))
        }
        Content::Idle => {
            ui.p.fill(a.center(26.0, 3.0), 1.5, c.dim.alpha(0.6));
            ("下拉搜索", Act::Toggle(What::Start))
        }
    };
    ui.spot(a, label, a.h / 2.0, action);
}

pub fn menu(ui: &mut Ui) {
    let mut a = ui.p.area().inset(10.0, 8.0);
    let style = ui.st.cfg.top_bar.island_style;
    let switch = if style == IslandStyle::Notch { "切换为悬浮岛" } else { "切换为刘海" };
    for (icon, label, act) in [
        (g::SETTINGS, "设置", Act::Open(What::Settings(Page::General))),
        (g::HEADPHONES, "黑胶播放器", Act::Open(What::Player { fullscreen: false })),
        (
            g::WINDOW,
            switch,
            Act::Set(Rc::new(|cfg| {
                cfg.top_bar.island_style = if cfg.top_bar.island_style == IslandStyle::Notch { IslandStyle::Floating } else { IslandStyle::Notch };
            })),
        ),
        (g::DOWNLOAD, "检查更新", Act::LookForUpdate),
        (g::APPS, "恢复 Windows 任务栏", Act::Set(Rc::new(|cfg| cfg.general.replace_taskbar = false))),
        (g::POWER, "完全退出", Act::Quit),
    ] {
        let r = a.cut_top(36.0);
        let mut row = r.inset(6.0, 0.0);
        ui.p.icon(icon, row.cut_left(30.0), 15.0, ui.c.dim);
        ui.text(label, row, 13.0, 500, ui.c.text);
        ui.spot(r, label, 7.0, act);
    }
}

pub fn media(ui: &mut Ui, player: Option<bool>) {
    let (st, c, area) = (ui.st, ui.c, ui.p.area());
    let w = area.w.min(680.0);
    let mut a = area.center(w, area.h).inset(16.0, 14.0);
    if let Some(full) = player {
        let mut head = a.cut_top(36.0);
        ui.icon_button(head.cut_right(32.0), g::CLOSE, "关闭播放器", Act::Close);
        ui.button(head.cut_right(108.0), None, if full { "窗口模式" } else { "全屏歌词" }, Kind::Normal, Act::Open(What::Player { fullscreen: !full }));
        ui.text("黑胶播放器", head, 16.0, 650, c.text);
        a.cut_top(12.0);
    }
    if st.track.is_none() {
        ui.empty(a, g::HEADPHONES, "暂无播放", "在音乐应用中播放歌曲后，这里会显示歌词");
        return;
    }
    home::media(ui, a.cut_top(116.0));
    a.cut_top(8.0);
    if player.is_none() {
        let mut buttons = a.cut_bottom(34.0);
        let half = (buttons.w - 8.0) * 0.5;
        ui.button(buttons.cut_left(half), Some(g::HEADPHONES), "黑胶播放器", Kind::Normal, Act::Open(What::Player { fullscreen: false }));
        buttons.cut_left(8.0);
        ui.button(buttons, None, "全屏歌词", Kind::Primary, Act::Open(What::Player { fullscreen: true }));
    } else if st.cfg.lyrics.enabled {
        let mut controls = a.cut_bottom(32.0);
        for (label, act) in
            [("慢 0.2 秒", Act::LyricsOffset(-200)), ("快 0.2 秒", Act::LyricsOffset(200)), ("重新加载", Act::ReloadLyrics), ("粘贴汽水链接", Act::ImportQishuiShare), ("粘贴 LRC", Act::ImportLrc)]
        {
            let width = a.w / 5.0;
            let r = controls.cut_left(width).inset(2.0, 0.0);
            if st.lyrics_loading && !matches!(act, Act::LyricsOffset(_)) {
                ui.center(label, r, 13.0, 500, c.dim);
            } else {
                ui.button(r, None, label, Kind::Normal, act);
            }
        }
        let info = st.lyrics_notice.clone().unwrap_or_else(|| format!("歌词偏移 {:+} ms", st.current_lyrics_offset()));
        ui.center(&info, a.cut_bottom(34.0), 12.0, 450, c.dim);
    }
    let index = st.lyric_index();
    let lines = st.lyrics.as_ref().map_or(&[][..], |l| l.lines.as_slice());
    let caption = if !st.cfg.lyrics.enabled {
        "歌词已关闭"
    } else if st.lyrics_loading {
        "正在查找歌词…"
    } else if lines.is_empty() {
        "暂无同步歌词"
    } else {
        "前奏"
    };
    let full = player == Some(true);
    let step = if full {
        58.0
    } else if player.is_some() {
        36.0
    } else {
        24.0
    };
    let radius = if player.is_some() { ((a.h / step - 1.0) / 2.0).floor().max(0.0) as i32 } else { 0 };
    let row = a.center(a.w, step).offset(0.0, if player.is_none() { -step / 2.0 } else { 0.0 });
    for delta in -radius..=radius.max(1) {
        let line = (index.map_or(-1, |i| i as i32) + delta).try_into().ok().and_then(|i: usize| lines.get(i));
        let text = line.and_then(|l| l.text.lines().next()).unwrap_or(if delta == 0 { caption } else { "" });
        let r = row.offset(0.0, delta as f32 * step);
        if delta == 0 {
            ui.center(
                text,
                r,
                if full {
                    25.0
                } else if player.is_some() {
                    18.0
                } else {
                    14.0
                },
                600,
                c.text,
            );
        } else if r.bottom() <= a.bottom() {
            ui.center(text, r, if full { 18.0 } else { 12.5 }, 400, c.dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::util::SystemLook;
    use std::time::Duration;

    fn state() -> State {
        State::new(Default::default(), SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None })
    }

    #[test]
    fn island_stays_centered_and_notch_clips_only_its_upper_corners() {
        let mut st = state();
        st.main = 1;
        assert!(enabled(&st, 1) && !enabled(&st, 2));
        st.cfg.top_bar.all_screens = true;
        assert!(enabled(&st, 2));
        for width in [480.0, 853.33, 1920.0] {
            st.cfg.top_bar.island_style = IslandStyle::Floating;
            let floating = island_rect(&st, width);
            assert!((floating.cx() - width / 2.0).abs() < 0.01);
            assert_eq!(floating.y, 4.0);
            st.cfg.top_bar.island_style = IslandStyle::Notch;
            let notch = island_rect(&st, width);
            assert_eq!(notch.cx(), floating.cx());
            assert_eq!(notch.y + NOTCH_RADIUS, 0.0);
            assert_eq!(notch.bottom(), floating.bottom());
            assert!(notch.bottom() <= HEIGHT);
        }
    }

    #[test]
    fn code_preempts_timer_and_routing_can_be_disabled() {
        let mut st = state();
        let until = Instant::now() + Duration::from_secs(60);
        st.timer = Some(Timer { total: 60, ends: until, paused: None, focus: true });
        assert_eq!(content(&st), Content::Timer);
        st.code = Some(Code { digits: "123456".into(), from: String::new(), copied: false, until });
        assert_eq!(content(&st), Content::Code);
        assert_eq!(st.pill(), Pill::Idle);
        st.cfg.top_bar.route_alerts_to_island = false;
        assert_eq!(content(&st), Content::Idle);
        assert_eq!(st.pill(), Pill::Code);
    }

    #[test]
    fn track_offset_advances_the_active_line_and_changes_the_fade_key() {
        let mut st = state();
        st.track = Some(smooth_platform::media::Track {
            app: "Music".into(),
            title: "Title".into(),
            artist: "Artist".into(),
            cover: None,
            playing: false,
            position: 0.8,
            duration: 10.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 1,
        });
        st.lyrics_key = st.track.as_ref().unwrap().song_key();
        st.lyrics = Some(smooth_core::lyrics::SyncedLyrics {
            source: smooth_core::config::LyricsSource::Lrclib,
            title: "Title".into(),
            artist: "Artist".into(),
            instrumental: false,
            lines: smooth_core::lyrics::parse_lrc("[00:00.00]First\n[00:01.00]Next"),
        });
        st.cfg.lyrics.default_offset_ms = 100;
        let first = island_key(&st);
        assert_eq!(st.current_lyric_line().unwrap().text, "First");
        st.cfg.lyrics.track_offsets.insert(st.lyrics_key.clone(), 100);
        assert_eq!(st.current_lyric_line().unwrap().text, "Next");
        assert_ne!(first, island_key(&st));
    }
}
