//! The turntable has its own clock. Seeking or receiving a new timeline must
//! never reset it, and time spent paused must not be integrated.
use crate::state::*;
use crate::ui::*;
use smooth_core::{
    color::{rgb, Color},
    config::LyricsSource,
    date::countdown,
    rect, Rect,
};
use smooth_motion::Spring;
use smooth_platform::media::Cmd;
use std::{f32::consts::TAU, rc::Rc, time::Instant};

#[derive(Default)]
pub struct Vinyl {
    angle: f32,
    last: Option<Instant>,
}
impl Vinyl {
    pub fn update(&mut self, now: Instant, spinning: bool) {
        if let Some(last) = self.last {
            self.angle = (self.angle + now.duration_since(last).as_secs_f32() * TAU / 18.0) % TAU;
        }
        self.last = spinning.then_some(now);
    }
}

pub fn source(src: LyricsSource) -> &'static str {
    match src {
        LyricsSource::Qishui => "汽水音乐",
        LyricsSource::Netease => "网易云音乐",
        LyricsSource::QqMusic => "QQ音乐",
        LyricsSource::Kugou => "酷狗音乐",
        LyricsSource::Lrclib => "LRCLIB",
    }
}

pub fn caption(st: &State) -> &'static str {
    if !st.cfg.lyrics.enabled {
        "歌词已关闭"
    } else if st.lyrics_loading {
        "正在查找歌词…"
    } else if st.lyrics.as_ref().is_some_and(|l| l.instrumental) {
        "纯音乐"
    } else if st.lyrics.as_ref().is_some_and(|l| !l.lines.is_empty()) {
        "前奏"
    } else {
        "暂无同步歌词"
    }
}

pub fn draw(ui: &mut Ui, full: bool) {
    let (st, c, area) = (ui.st, ui.c, ui.p.area());
    let vinyl = st.cfg.lyrics.vinyl_style;
    let tint = super::bar::music_color(st);
    ui.p.fill_gradient(area, if full { 0.0 } else { 11.0 }, &[(0.0, tint.alpha(if full { 0.25 } else { 0.16 })), (0.65, tint.alpha(0.0))], true);
    let mut a = area.inset(22.0, 16.0);
    let mut head = a.cut_top(32.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, "关闭播放器", Act::Close);
    head.cut_right(8.0);
    ui.button(head.cut_right(92.0), None, if full { "窗口模式" } else { "全屏歌词" }, Kind::Normal, Act::Open(What::Player { fullscreen: !full }));
    head.cut_right(8.0);
    ui.button(head.cut_right(92.0), None, if vinyl { "切换封面" } else { "切换黑胶" }, Kind::Normal, Act::Set(Rc::new(|c| c.lyrics.vinyl_style ^= true)));
    ui.p.icon(g::HEADPHONES, head.cut_left(26.0), 16.0, c.accent);
    head.cut_left(6.0);
    ui.text(if vinyl { "黑胶播放器" } else { "正在播放" }, head, 15.0, 600, c.text);
    let Some(t) = &st.track else {
        ui.empty(a, g::HEADPHONES, "暂无播放", "请在音乐应用中播放一首歌");
        return;
    };
    let mut a = a.center(a.w.min(1540.0), a.h.min(940.0));
    a.cut_top(12.0);
    let mut left = a.cut_left(a.w * 0.42).inset(10.0, 0.0);
    let big = full && left.w > 408.0 && a.h > 620.0;
    a.cut_left(if big { 64.0 } else { 24.0 });
    let mut controls = left.cut_bottom(if big { 240.0 } else { 174.0 });
    let side = (left.h - 16.0).min(left.w * 0.87).max(1.0);
    let disc = left.center(side, side);
    if vinyl {
        record(ui, disc, t.playing)
    } else {
        for i in 1..=12 {
            let d = side + i as f32 * 2.0;
            ui.p.fill(disc.center(d, d), side * 0.09, tint.alpha(0.025));
        }
        cover(ui, disc, side * 0.08, 0.0);
    }
    ui.center(&t.title, controls.cut_top(if big { 50.0 } else { 31.0 }), if big { 30.0 } else { 20.0 }, 650, c.text);
    let info = controls.cut_top(28.0);
    let artist = if t.artist.is_empty() { &t.app } else { &t.artist };
    let src = st.lyrics.as_ref().map(|l| source(l.source));
    let badge = src.map_or(0.0, |s| ui.p.measure(s, 11.0, 600) + 24.0);
    let mut row = info.center(info.w.min(ui.p.measure(artist, 14.0, 400) + badge + if t.sources > 1 { 32.0 } else { 0.0 } + 3.0), info.h);
    if t.sources > 1 {
        ui.icon_button(row.cut_right(32.0), g::CAST, "切换播放源", Act::Media(Cmd::Other));
    }
    if let Some(s) = src {
        let r = row.cut_right(badge).inset(4.0, 4.0);
        ui.p.fill(r, 10.0, c.track);
        ui.center(s, r, 11.0, 600, c.text);
    }
    ui.center(artist, row, 14.0, 400, c.dim);
    let volume = controls.cut_bottom(30.0);
    let mut volume = volume.center(volume.w.min(218.0), 20.0);
    ui.p.icon(super::bar::volume_glyph(st), volume.cut_left(32.0), 14.0, c.dim);
    ui.slider(volume, if st.sound.muted { 0.0 } else { st.sound.volume }, None, "系统音量", Slide::Volume);
    let mut line = controls.cut_top(controls.h * 0.44);
    let now = t.now();
    ui.text(&countdown(now as i64), line.cut_left(46.0), 11.5, 450, c.dim);
    ui.right(&countdown(t.duration as i64), line.cut_right(46.0), 11.5, 450, c.dim);
    let v = if t.duration > 0.0 { (now / t.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let rail = line.center(line.w, 4.0);
    ui.p.fill(rail, 2.0, c.track);
    ui.p.fill(rect(rail.x, rail.y, v * rail.w, rail.h), 2.0, c.accent);
    if t.can_seek && t.duration > 0.0 {
        ui.p.circle(rail.x + rail.w * v, rail.cy(), 5.0, c.text);
        let s = ui.spot(line.center(line.w, 22.0), "播放进度", 0.0, Act::Slide(Slide::Seek));
        s.role = Role::Slider;
        s.value = v;
        s.glow = None;
    }
    super::home::transport_keys(ui, controls, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    let footer = a.cut_bottom(30.0);
    ui.center(st.lyrics_notice.as_deref().unwrap_or("点击偏移值归零  ·  复制汽水音乐分享链接后可粘贴导入"), footer, 12.0, 400, c.dim);
    let tools = a.cut_bottom(34.0);
    let compact = tools.w < 410.0;
    let mut tools = if compact { a.cut_bottom(36.0).center(tools.w.min(224.0), 32.0) } else { tools.center(tools.w.min(490.0), 32.0) };
    offset(ui, tools.cut_left(if compact { tools.w } else { 192.0 }), st.current_lyrics_offset(), false);
    if compact {
        tools = rect(a.x, a.bottom() + 36.0, a.w, 32.0);
    }
    let width = tools.w;
    ui.button(tools.cut_left(width * 0.24).inset(2.0, 0.0), None, "双语", if st.cfg.lyrics.bilingual { Kind::Primary } else { Kind::Normal }, Act::Set(Rc::new(|c| c.lyrics.bilingual ^= true)));
    ui.button(tools.cut_left(width * 0.34).inset(2.0, 0.0), None, "重抓歌词", Kind::Normal, Act::ReloadLyrics);
    ui.button(tools.inset(2.0, 0.0), None, "粘贴汽水链接", Kind::Normal, Act::ImportQishuiShare);
    lyrics(ui, a.inset(0.0, 8.0), big);
}

pub fn offset(ui: &mut Ui, mut a: Rect, ms: i32, default: bool) {
    let w = a.w;
    let label = format!("{:+.1}s", ms as f64 / 1000.0);
    for (s, delta, width) in [("−0.5s", -500, 0.30), (label.as_str(), 0, 0.40), ("+0.5s", 500, 0.30)] {
        let act = if default { Act::Set(Rc::new(move |c| c.lyrics.default_offset_ms = if delta == 0 { 0 } else { ms.saturating_add(delta) })) } else { Act::LyricsOffset(delta) };
        ui.button(a.cut_left(width * w).inset(1.5, 0.0), None, s, Kind::Normal, act);
    }
}

// In cover mode only animate the short transition following a timestamp.
pub fn line_motion(st: &State) -> Option<f32> {
    let track = st.track.as_ref().filter(|t| t.playing && st.look.animations)?;
    let start = st.current_lyric_line()?.time_ms;
    let ms = (track.now() * 1000.0) as i64;
    let elapsed = ms.saturating_add(st.current_lyrics_offset() as i64).saturating_sub(start);
    (0..550).contains(&elapsed).then_some(elapsed as f32 / 1000.0)
}

fn lyrics(ui: &mut Ui, a: Rect, big: bool) {
    let (st, c) = (ui.st, ui.c);
    let Some(song) = st.lyrics.as_ref().filter(|l| !l.lines.is_empty()) else {
        ui.empty(a, g::HEADPHONES, caption(st), if st.cfg.lyrics.enabled { "可重抓歌词或粘贴汽水分享链接" } else { "请在设置中开启同步歌词" });
        return;
    };
    let current = st.lyric_index().map_or(-1, |i| i as isize);
    let shift = line_motion(st).map_or(0.0, |elapsed| Spring::new(16.0, 1.0).sample(1.0, 0.0, 0.0, elapsed).0);
    let step = (a.h / 8.0).clamp(if big { 70.0 } else { 47.0 }, if big { 104.0 } else { 60.0 });
    ui.p.clip(a);
    for delta in -4..=6 {
        let i = current + delta;
        let line = song.lines.get(i as usize);
        if line.is_none() && i != -1 {
            continue;
        }
        let d = delta as f32 + shift;
        let y = a.y + a.h * 0.4375 + step * d;
        let strength = (1.0 - d.abs()).max(0.0);
        let opacity = (1.0 - 0.19 * d.abs()).max(0.13) * ((y - a.y).min(a.bottom() - y) / (step * 0.65)).clamp(0.0, 1.0);
        let text = line.map_or(if i == current { "前奏" } else { "" }, |l| l.text.lines().next().unwrap_or_default());
        let trans = line.and_then(|l| l.translation.as_deref()).filter(|s| st.cfg.lyrics.bilingual && !s.is_empty());
        let size = ((if big { 23.0 + 9.0 * strength } else { 16.0 + 5.0 * strength }) * 4.0).round() / 4.0;
        let weight = if strength > 0.5 { 650 } else { 450 };
        let h = if big { 40.0 } else { 27.0 };
        let sub = if big { 28.0 } else { 20.0 };
        let mut row = rect(a.x, y - h * 0.5 - if trans.is_some() { sub * 0.5 } else { 0.0 }, a.w, h);
        let fit = |s: &str, size: f32, weight: u16| ((size * a.w / ui.p.measure(s, size, weight).max(a.w)).max(11.0) * 4.0).floor() / 4.0;
        ui.center(text, row, fit(text, size, weight), weight, c.text.alpha(opacity));
        if let Some(s) = trans {
            row.y += h;
            row.h = sub;
            ui.center(s, row, fit(s, if big { 18.0 } else { 13.0 }, 400), 400, c.text.alpha(opacity * 0.68));
        }
    }
    ui.p.unclip();
}

pub fn cover(ui: &Ui, r: Rect, radius: f32, angle: f32) {
    if let Some((_, img, _)) = &ui.st.cover {
        ui.p.image_rotated(img, r, radius, 1.0, angle);
    } else {
        ui.p.fill_gradient(r, radius, &[(0.0, ui.c.accent), (1.0, ui.c.track)], false);
        ui.p.icon(g::HEADPHONES, r, r.w * 0.32, ui.c.text);
    }
}

fn record(ui: &Ui, r: Rect, playing: bool) {
    let (p, x, y, b) = (&ui.p, r.cx(), r.cy(), r.w / 2.0);
    let angle = ui.st.vinyl.angle;
    p.circle(x, y + 4.0, b, Color::BLACK.alpha(0.26));
    p.fill_gradient(r, b, &[(0.0, rgb(0x090a10)), (0.28, rgb(0x30313a)), (0.52, rgb(0x0b0c11)), (0.74, rgb(0x232530)), (1.0, rgb(0x08090d))], true);
    for i in 0..30 {
        let radius = b * (0.46 + i as f32 * 0.0175);
        p.arc(x, y, radius, 0.65, 0.0, 1.0, Color::WHITE.alpha(if i % 5 == 0 { 0.19 } else { 0.08 }));
    }
    for i in [3, 9, 15, 24, 28] {
        let radius = b * (0.46 + i as f32 * 0.0175);
        for from in [0.27, 0.77] {
            p.arc(x, y, radius, 0.9, from, from + 0.11, Color::WHITE.alpha(0.16));
        }
    }
    let label = r.center(b * 0.88, b * 0.88);
    cover(ui, label, b * 0.44, angle);
    p.stroke(label, b * 0.44, 2.0, Color::BLACK.alpha(0.7));
    p.circle(x, y, 4.0, rgb(0x171821));
    let (sin, cos) = angle.sin_cos();
    p.circle(x + b * 0.39 * sin, y - b * 0.39 * cos, 2.0, Color::WHITE.alpha(0.85));
    let start = (x + b * 0.93, y - b * 0.86);
    let elbow = (x + b * if playing { 0.86 } else { 1.04 }, y - b * 0.06);
    let tip = (elbow.0 - b * if playing { 0.18 } else { 0.05 }, y + b * 0.17);
    let silver = rgb(0xd2d1da);
    for (a, z) in [(start, elbow), (elbow, tip)] {
        p.line(a, z, 6.0, rgb(0x292931));
        p.line(a, z, 3.0, silver);
    }
    p.circle(start.0, start.1, 11.0, rgb(0x171821));
    p.circle(start.0, start.1, 7.0, silver);
    p.circle(start.0, start.1, 3.0, rgb(0x393943));
    p.line(((tip.0 + elbow.0) * 0.5, (tip.1 + elbow.1) * 0.5), tip, 9.0, silver);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_ignores_paused_time_and_wraps() {
        let mut v = Vinyl::default();
        let start = Instant::now();
        let at = |s| start + std::time::Duration::from_secs(s);
        v.update(start, true);
        v.update(at(9), false);
        assert!((v.angle - TAU * 0.5).abs() < 0.001);
        v.update(at(1000), true);
        v.update(at(1010), true);
        assert!((v.angle - TAU / 18.0).abs() < 0.001);
    }
}
