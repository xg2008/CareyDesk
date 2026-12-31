//! Desktop project directories and shortcuts. Drops copy, never move.
//! Includes compact title-only stow bars, macOS Genie stow/expand curves,
//! deterministic title marquee scrolling, and per-zone sorting.
use crate::{
    app::{App, Tick},
    jobs::Msg,
    state::*,
    ui::*,
};
use smooth_compose::painter::Align;
use smooth_core::{
    color::Color,
    config::{Config, DesktopFenceZone as Zone, FenceSort},
    rect, Rect,
};
use smooth_platform::util;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::UNIX_EPOCH,
};

pub const HEADER: f32 = 44.0;
pub const STOW_HEIGHT: f32 = 38.0;
pub const MIN_W: f32 = 264.0;
pub const MIN_H: f32 = 156.0;

pub const STOW_DURATION_MS: u64 = 300;
pub const WAVE_STAGGER_MS: u64 = 35;
pub const MAX_BOTTOM_PINCH_RATIO: f32 = 0.12;

pub const MARQUEE_SPEED_DIP_S: f32 = 36.0;
pub const MARQUEE_PAUSE_S: f32 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StowDirection {
    Stow,
    Expand,
}

/// Deterministic snapshot of a single frame along the macOS Genie stow/expand curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenieFrame {
    /// 0.0 = fully expanded, 1.0 = fully stowed bar.
    pub progress: f32,
    /// Rendered height in DIPs.
    pub height: f32,
    /// Total horizontal bottom-edge inward pinch as a ratio of width (0.0..=0.14).
    pub bottom_inset_ratio: f32,
    /// Opacity of the body grid and footer (0.0..=1.0).
    pub content_opacity: f32,
    /// Vertical squash factor for the body content (0.0..=1.0).
    pub content_scale_y: f32,
    /// Horizontal taper factor for the body content (0.86..=1.0).
    pub content_scale_x: f32,
    /// Crossfade blend toward compact stowed-bar chrome (0.0 = expanded chrome, 1.0 = stowed bar).
    pub bar_blend: f32,
    /// Corner radius in DIPs.
    pub radius: f32,
    /// True once the transition has reached its resting endpoint.
    pub settled: bool,
}

/// Sample the deterministic macOS Genie + damped-spring stow/expand animation curve at `t in [0.0, 1.0]`.
pub fn sample_genie(direction: StowDirection, t: f32, expanded_h: f32, stowed_h: f32, reduced_motion: bool) -> GenieFrame {
    let expanded_h = expanded_h.max(MIN_H);
    let stowed_h = stowed_h.clamp(28.0, HEADER);
    let u = if reduced_motion { 1.0 } else { t.clamp(0.0, 1.0) };
    let settled = u >= 1.0;

    // Raw stow progress: 0.0 = expanded, 1.0 = stowed.
    let raw_stow = match direction {
        StowDirection::Stow => u,
        StowDirection::Expand => 1.0 - u,
    };

    if u <= 0.0 {
        return if direction == StowDirection::Stow {
            GenieFrame {
                progress: 0.0,
                height: expanded_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 1.0,
                content_scale_y: 1.0,
                content_scale_x: 1.0,
                bar_blend: 0.0,
                radius: 22.0,
                settled: false,
            }
        } else {
            GenieFrame {
                progress: 1.0,
                height: stowed_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 0.0,
                content_scale_y: 0.0,
                content_scale_x: 1.0,
                bar_blend: 1.0,
                radius: stowed_h * 0.5,
                settled: false,
            }
        };
    }
    if u >= 1.0 {
        return if direction == StowDirection::Stow {
            GenieFrame {
                progress: 1.0,
                height: stowed_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 0.0,
                content_scale_y: 0.0,
                content_scale_x: 1.0,
                bar_blend: 1.0,
                radius: stowed_h * 0.5,
                settled: true,
            }
        } else {
            GenieFrame {
                progress: 0.0,
                height: expanded_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 1.0,
                content_scale_y: 1.0,
                content_scale_x: 1.0,
                bar_blend: 0.0,
                radius: 22.0,
                settled: true,
            }
        };
    }

    // Smooth macOS-like acceleration/deceleration plus a subtle damped spring tail that vanishes at u=0 and u=1.
    let smooth = u * u * (3.0 - 2.0 * u);
    let ease_out = 1.0 - (1.0 - u).powi(3);
    let blend_ease = smooth * 0.68 + ease_out * 0.32;
    let spring_tail = (-5.2 * u).exp() * (u * std::f32::consts::PI * 2.5).sin() * (1.0 - u) * 0.035;
    let travel = (blend_ease + spring_tail).clamp(0.0, 1.018);

    let stow_t = match direction {
        StowDirection::Stow => travel,
        StowDirection::Expand => (1.0 - travel).clamp(0.0, 1.018),
    };

    let height = (expanded_h + (stowed_h - expanded_h) * stow_t).clamp(stowed_h - 2.0, expanded_h + 4.0);
    // Bell-shaped bottom-edge suction pinch peaking around mid-flight (~11.9% at t=0.45, right inside 8%-14%).
    let pinch_env = (raw_stow * std::f32::consts::PI).sin().max(0.0).powf(0.85);
    let bottom_inset_ratio = pinch_env * MAX_BOTTOM_PINCH_RATIO;

    // Content fades and compresses vertically as it pulls into the header bar.
    let content_opacity = (1.0 - raw_stow * 1.12).clamp(0.0, 1.0);
    let content_scale_y = ((height - stowed_h) / (expanded_h - stowed_h).max(1.0)).clamp(0.0, 1.0);
    let content_scale_x = (1.0 - bottom_inset_ratio * 0.65).clamp(0.86, 1.0);
    let bar_blend = stow_t.clamp(0.0, 1.0);
    let radius = 22.0 + (stowed_h * 0.5 - 22.0) * bar_blend;

    GenieFrame {
        progress: raw_stow.clamp(0.0, 1.0),
        height,
        bottom_inset_ratio,
        content_opacity,
        content_scale_y,
        content_scale_x,
        bar_blend,
        radius,
        settled,
    }
}

/// Order zones top-to-bottom, then left-to-right, with ~35ms stagger per zone for wave stow/expand.
pub fn wave_stagger_order(rects: &[(usize, Rect)]) -> Vec<(usize, u64)> {
    let mut ordered = rects.to_vec();
    ordered.sort_by(|(_, a), (_, b)| {
        let ay = (a.y / 32.0).round() as i32;
        let by = (b.y / 32.0).round() as i32;
        ay.cmp(&by).then_with(|| a.x.total_cmp(&b.x))
    });
    ordered.into_iter().enumerate().map(|(rank, (idx, _))| (idx, rank as u64 * WAVE_STAGGER_MS)).collect()
}

/// Deterministic marquee sampling for overflowing minimized bar titles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarqueeFrame {
    pub offset: f32,
    pub overflow: f32,
    pub active: bool,
}

pub fn sample_marquee(text_width: f32, viewport_width: f32, elapsed_s: f32, hovered: bool, enabled: bool) -> MarqueeFrame {
    let overflow = (text_width - viewport_width).max(0.0);
    if !enabled || overflow <= 1.0 {
        return MarqueeFrame { offset: 0.0, overflow: 0.0, active: false };
    }
    let travel_s = (overflow / MARQUEE_SPEED_DIP_S).max(0.1);
    let cycle_s = MARQUEE_PAUSE_S * 2.0 + travel_s * 2.0;
    let t = elapsed_s.max(0.0).rem_euclid(cycle_s);
    let offset = if t <= MARQUEE_PAUSE_S {
        0.0
    } else if t <= MARQUEE_PAUSE_S + travel_s {
        ((t - MARQUEE_PAUSE_S) * MARQUEE_SPEED_DIP_S).min(overflow)
    } else if t <= MARQUEE_PAUSE_S * 2.0 + travel_s {
        overflow
    } else {
        (overflow - (t - MARQUEE_PAUSE_S * 2.0 - travel_s) * MARQUEE_SPEED_DIP_S).max(0.0)
    };
    MarqueeFrame { offset, overflow, active: !hovered }
}

/// Available title viewport width inside a stowed bar of width `bar_w` (clear of left padding and right expand button).
pub fn stowed_title_rect(bar_w: f32, bar_h: f32) -> Rect {
    let left_pad = 14.0;
    let right_reserved = 44.0;
    rect(left_pad, 0.0, (bar_w - left_pad - right_reserved).max(1.0), bar_h)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FenceEntryMeta {
    pub is_dir: bool,
    pub modified: u64,
}

pub fn new_zone(title: &str) -> Zone {
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    Zone { id: format!("{title}-{stamp}"), title: title.into(), ..Default::default() }
}

pub fn toggle(c: &mut Config) {
    c.fences.enabled ^= true;
    if c.fences.enabled && c.fences.zones.is_empty() {
        use windows::Win32::UI::Shell::*;
        let mut first = new_zone("常用工作区");
        first.folder_path = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok().map(util::take) };
        c.fences.zones = vec![first, new_zone("快捷收纳")];
    }
}

pub fn change(i: usize, f: impl Fn(&mut Zone) + 'static) -> Act {
    Act::Set(Rc::new(move |c| {
        if let Some(z) = c.fences.zones.get_mut(i) {
            f(z)
        }
    }))
}
pub fn remove(i: usize) -> Act {
    Act::Set(Rc::new(move |c| {
        if i < c.fences.zones.len() {
            c.fences.zones.remove(i);
        }
    }))
}
pub fn rename(ui: &mut Ui) {
    let mut r = ui.p.area().inset(18.0, 12.0);
    ui.text("重命名主题", r.cut_top(32.0), 15.0, 600, ui.c.text);
    ui.field(r.cut_top(38.0), Field::FenceName, "收纳区主题名称", None, 14.0);
    let mut row = r.cut_bottom(34.0);
    ui.button(row.cut_right(90.0), None, "保存", Kind::Primary, Act::Submit(Field::FenceName));
    ui.button(row.cut_right(90.0), None, "取消", Kind::Quiet, Act::Close);
}
pub fn trigger(width: f32) -> Rect {
    rect(width - 168.0, 6.0, 32.0, 32.0)
}

pub fn open_target(zone: &Zone, desktop: Option<&Path>) -> Option<PathBuf> {
    if let Some(root) = zone.root() {
        let p = PathBuf::from(root);
        if p.is_dir() {
            return Some(p);
        }
    }
    for candidate in zone.folder_paths.iter().chain(&zone.entries) {
        let p = Path::new(candidate);
        if let Some(parent) = p.parent().filter(|parent| parent.is_dir()) {
            return Some(parent.to_path_buf());
        }
        if p.is_dir() {
            return Some(p.to_path_buf());
        }
    }
    desktop.filter(|d| d.is_dir()).map(Path::to_path_buf)
}

#[derive(Debug, PartialEq)]
enum Badge {
    Folder,
    File,
    Extension(String),
}

fn badge_for(path: &Path, directory: Option<bool>) -> Badge {
    if directory.unwrap_or_else(|| path.is_dir()) {
        return Badge::Folder;
    }
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
    if ext.is_empty() || ext.len() > 4 {
        Badge::File
    } else {
        Badge::Extension(ext)
    }
}

const LABEL_SIZE: f32 = 12.;
const LABEL_HEIGHT: f32 = 36.;

fn grid(area: Rect, icon: f32) -> (usize, usize) {
    let cols = (area.w / 124.).floor().max(1.) as usize;
    let rows = (area.h / (icon + LABEL_HEIGHT + 12.)).floor().max(1.) as usize;
    (cols, rows)
}

// Prefer a complete project suffix on line two. DirectWrite handles arbitrary
// filenames, including CJK and unbroken runs, and trims only the last line.
fn label(name: &str, width: f32, measure: impl Fn(&str) -> f32) -> std::borrow::Cow<'_, str> {
    let dated = matches!(name.as_bytes(), [b'0'..=b'9', b'0'..=b'9', b'-', b'0'..=b'9', b'0'..=b'9', b'-', ..]);
    if dated {
        if let Some((i, _)) = name.match_indices('-').nth(2) {
            let (prefix, project) = name.split_at(i + 1);
            if !project.is_empty() && measure(prefix) <= width && measure(project) <= width {
                return format!("{prefix}\n{project}").into();
            }
        }
    }
    if measure(name) > width {
        // Keep extensions intact and balance both lines around a separator.
        let mut best = None;
        let mut difference = f32::INFINITY;
        for (i, _) in name.match_indices(['-', '_', ' ']) {
            let (first, last) = name.split_at(i + 1);
            let (a, b) = (measure(first), measure(last));
            if !last.is_empty() && a.max(b) <= width && (a - b).abs() < difference {
                best = Some((first, last));
                difference = (a - b).abs();
            }
        }
        if let Some((first, last)) = best {
            return format!("{first}\n{last}").into();
        }
    }
    name.into()
}

/// Draw a crisp native wireframe Stow / Expand icon inside `r`.
pub fn draw_stow_icon(p: &smooth_compose::Painter, r: Rect, stowed: bool, col: Color, accent: Color) {
    let box_r = r.center(15.0, 14.0);
    if stowed {
        // Compact title bar strip + downward chevron indicating expand.
        let top_bar = rect(box_r.x, box_r.y + 1.0, box_r.w, 4.0);
        p.fill(top_bar, 2.0, accent.alpha(0.32));
        p.stroke(top_bar, 2.0, 1.35, col);
        let cx = box_r.cx();
        let cy = box_r.y + 9.2;
        p.line((cx - 3.6, cy - 1.4), (cx, cy + 2.2), 1.5, col);
        p.line((cx, cy + 2.2), (cx + 3.6, cy - 1.4), 1.5, col);
    } else {
        // Rounded window frame + emphasized top bar + upward chevron into top bar.
        p.stroke(box_r, 3.2, 1.3, col);
        let bar_y = box_r.y + 4.4;
        p.fill(rect(box_r.x + 1.2, box_r.y + 1.2, box_r.w - 2.4, 3.0), 1.4, accent.alpha(0.28));
        p.line((box_r.x + 0.8, bar_y), (box_r.right() - 0.8, bar_y), 1.2, col);
        let cx = box_r.cx();
        let cy = box_r.y + 9.8;
        p.line((cx - 3.2, cy + 1.2), (cx, cy - 2.0), 1.45, col);
        p.line((cx, cy - 2.0), (cx + 3.2, cy + 1.2), 1.45, col);
    }
}

pub fn sort_entries(entries: &mut [String], zone: &Zone, meta: &HashMap<String, FenceEntryMeta>, dirs: &HashMap<String, bool>) {
    let display = |p: &str| -> String {
        zone.display_names
            .get(p)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned())
            .to_ascii_lowercase()
    };
    let is_dir = |p: &str| meta.get(p).map(|m| m.is_dir).or_else(|| dirs.get(p).copied()).unwrap_or_else(|| Path::new(p).is_dir());
    let modified = |p: &str| meta.get(p).map(|m| m.modified).unwrap_or(0);
    let ext = |p: &str| {
        if is_dir(p) {
            String::new()
        } else {
            Path::new(p).extension().and_then(|e| e.to_str()).unwrap_or("~").to_ascii_lowercase()
        }
    };
    match zone.sort {
        FenceSort::Name => entries.sort_by(|a, b| is_dir(b).cmp(&is_dir(a)).then_with(|| display(a).cmp(&display(b)))),
        FenceSort::Modified => entries.sort_by(|a, b| modified(b).cmp(&modified(a)).then_with(|| display(a).cmp(&display(b)))),
        FenceSort::Kind => entries.sort_by(|a, b| is_dir(b).cmp(&is_dir(a)).then_with(|| ext(a).cmp(&ext(b))).then_with(|| display(a).cmp(&display(b)))),
    }
}

fn collect_entries(st: &State, zone: &Zone) -> Vec<String> {
    let mut entries = match zone.root() {
        None => zone.entries.clone(),
        Some(path) => st.folders.get(path).cloned().unwrap_or_default(),
    };
    entries.retain(|p| !zone.excluded.iter().any(|q| p.eq_ignore_ascii_case(q)));
    if st.cfg.fences.dedup_desktop && zone.storage_root.is_none() {
        entries.retain(|p| !st.cfg.fences.zones.iter().any(|z| z.storage_root.as_deref() == Some(Path::new(p)) || z.desktop_link.as_deref() == Some(Path::new(p))));
    }
    for path in &zone.folder_paths {
        if !entries.iter().any(|p| p.eq_ignore_ascii_case(path)) {
            entries.push(path.clone());
        }
    }
    sort_entries(&mut entries, zone, &st.fence_meta, &st.fence_dirs);
    entries
}

pub fn draw(ui: &mut Ui, i: usize) {
    draw_with_state(ui, i, None, 0.0, false);
}

/// Draw a fence zone with optional mid-flight Genie animation state and marquee offset.
/// When `draw_surface_glass` is true (used during mid-flight Genie frames or offscreen previews),
/// this function paints the curved Genie glass body itself.
pub fn draw_with_state(ui: &mut Ui, i: usize, genie: Option<GenieFrame>, marquee_offset: f32, draw_surface_glass: bool) {
    let (st, c) = (ui.st, crate::tactile3d::palette(ui.st.material()));
    ui.c = c;
    let Some(zone) = st.cfg.fences.zones.get(i) else { return };
    let full_area = ui.p.area();

    // Mid-flight Genie animation path (0.0 < progress < 1.0)
    if let Some(frame) = genie.filter(|f| !f.settled && f.progress > 0.0 && f.progress < 1.0) {
        let cur_h = frame.height.min(full_area.h).max(STOW_HEIGHT);
        let cur_rect = rect(full_area.x, full_area.y, full_area.w, cur_h);
        if draw_surface_glass {
            ui.p.genie_glass(cur_rect, HEADER.min(cur_h), frame.radius, frame.bottom_inset_ratio, c.tint.0, c.tint.1, c.rim, c.dark);
        }
        // Header bar blends smoothly between expanded height and compact bar height.
        let hdr_h = HEADER + (STOW_HEIGHT - HEADER) * frame.bar_blend;
        let mut head = rect(full_area.x, full_area.y, full_area.w, hdr_h).inset(8.0, 0.0);
        let stow_btn = head.cut_right(32.0).center(28.0, 28.0);
        let stow_stowed = frame.bar_blend >= 0.5;
        ui.p.fill(stow_btn, 8.0, c.track.alpha(0.35 + 0.25 * frame.bar_blend));
        draw_stow_icon(ui.p, stow_btn, stow_stowed, c.text, c.accent);
        let aux_alpha = (1.0 - frame.bar_blend * 1.6).clamp(0.0, 1.0);
        if aux_alpha > 0.05 {
            let aux_col = c.dim.alpha(c.dim.a * aux_alpha);
            ui.p.icon(g::SETTINGS, head.cut_right(32.0).center(32.0, 32.0), 15.0, aux_col);
            ui.p.icon(g::ADD, head.cut_right(32.0).center(32.0, 32.0), 15.0, aux_col);
            ui.p.icon(if zone.locked { g::LOCK } else { g::PIN }, head.cut_right(32.0).center(32.0, 32.0), 15.0, aux_col);
            if st.cfg.converter.ring_enabled {
                ui.p.icon(g::PICTURE, head.cut_right(32.0).center(32.0, 32.0), 15.0, aux_col);
            }
        }
        head.cut_left(6.0);
        ui.text(&zone.title, head, 14.0, 600, c.text);

        // Compressed, tapered, softly fading body drawn inside transformed inner painter.
        if frame.content_opacity > 0.02 && cur_h > hdr_h + 4.0 {
            let body_src = rect(full_area.x, full_area.y + hdr_h, full_area.w, (full_area.h - hdr_h).max(1.0));
            let clip_box = rect(
                full_area.x + full_area.w * frame.bottom_inset_ratio * 0.22,
                full_area.y + hdr_h,
                full_area.w * (1.0 - frame.bottom_inset_ratio * 0.44),
                (cur_h - hdr_h - 3.0).max(1.0),
            );
            ui.p.clip(clip_box);
            let st_ref = ui.st;
            let ctx = ui.ctx;
            let pal = ui.c;
            ui.p.inner_transformed(body_src, frame.content_scale_x, frame.content_scale_y.max(0.08), frame.content_opacity, |p| {
                let inner_area = p.area();
                let mut inner_ui = Ui::new(p, st_ref, ctx);
                inner_ui.c = pal;
                draw_body(&mut inner_ui, i, zone, inner_area, false);
            });
            ui.p.unclip();
        }
        return;
    }

    // Compact title-only minimized glass bar
    if zone.collapsed {
        let bar = rect(full_area.x, full_area.y, full_area.w, full_area.h.min(STOW_HEIGHT));
        let expand_r = rect(bar.right() - 36.0, bar.cy() - 14.0, 28.0, 28.0);
        ui.p.fill(expand_r, 8.0, c.track.alpha(0.42));
        draw_stow_icon(ui.p, expand_r, true, c.text, c.accent);
        let expand_spot = ui.spot(expand_r, "展开收纳区", 8.0, Act::FenceStow(i));
        expand_spot.role = Role::Toggle(true);
        expand_spot.detail = zone.title.clone();
        expand_spot.tip = Some("展开收纳区".into());

        let title_r = stowed_title_rect(bar.w, bar.h).offset(bar.x, bar.y);
        let text_w = ui.p.measure(&zone.title, 13.5, 600);
        let style = Ui::style(13.5, 600, c.text, Align::Left);
        if text_w > title_r.w + 1.0 {
            ui.p.clip(title_r);
            ui.p.text(&zone.title, rect(title_r.x - marquee_offset, title_r.y, text_w + 12.0, title_r.h), style);
            ui.p.unclip();
        } else {
            ui.p.text(&zone.title, title_r, style);
        }
        return;
    }

    // Expanded state with top-right Stow button in the header action group.
    let mut a = full_area;
    let mut head = a.cut_top(HEADER).inset(8.0, 0.0);

    let stow_r = head.cut_right(32.0).center(28.0, 28.0);
    ui.p.fill(stow_r, 8.0, c.track.alpha(0.42));
    draw_stow_icon(ui.p, stow_r, false, c.text, c.accent);
    let stow_spot = ui.spot(stow_r, "收纳为横条", 8.0, Act::FenceStow(i));
    stow_spot.role = Role::Toggle(false);
    stow_spot.detail = zone.title.clone();
    stow_spot.tip = Some("收纳为横条".into());

    let menu = head.cut_right(32.0).center(32.0, 32.0);
    ui.icon_button(menu, g::SETTINGS, "分区设置", Act::Open(What::Project(crate::project::Panel::Settings(i)))).tip = Some("分区设置".into());
    ui.icon_button(head.cut_right(32.).center(32., 32.), g::ADD, "新建子文件夹", Act::Open(What::Project(crate::project::Panel::Child(i)))).tip = Some("新建子文件夹".into());
    let lock_label = if zone.locked { "解锁位置" } else { "锁定位置" };
    ui.icon_button(head.cut_right(32.0).center(32.0, 32.0), if zone.locked { g::LOCK } else { g::PIN }, lock_label, change(i, |z| z.locked ^= true)).tip = Some(lock_label.into());
    if st.cfg.converter.ring_enabled {
        head.cut_right(32.0);
        ui.icon_button(trigger(a.w), g::PICTURE, "拖入图片转换", Act::Open(What::Convert)).tip = Some("拖入图片转换".into());
    }
    head.cut_left(6.0);
    ui.text(&zone.title, head, 14.0, 600, c.text);

    draw_body(ui, i, zone, a, true);
}

fn draw_body(ui: &mut Ui, i: usize, zone: &Zone, mut a: Rect, interactive: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.p.line((a.x + 14.0, a.y), (a.right() - 14.0, a.y), 1.0, c.track);
    let entries = collect_entries(st, zone);
    let mut foot = a.cut_bottom(26.0).inset(14.0, 0.0);
    foot.cut_right(12.0);
    a = a.inset(8.0, 2.0);
    let icon = (zone.icon_size as f32).clamp(22.0, 44.0);
    let (cols, rows) = grid(a, icon);
    let rows = rows.min(entries.len().div_ceil(cols).max(1));
    let per = rows * cols;
    let pages = entries.len().div_ceil(per).max(1);
    let page = st.fence_pages.get(&i).copied().unwrap_or(0).min(pages - 1);
    if pages > 1 {
        if page + 1 < pages {
            if interactive {
                ui.icon_button(foot.cut_right(26.0), g::RIGHT, "下一页", Act::FencePage(i, true));
            } else {
                ui.p.icon(g::RIGHT, foot.cut_right(26.0), 15.0, c.dim);
            }
        } else {
            foot.cut_right(26.0);
        }
        ui.center(&format!("{}/{}", page + 1, pages), foot.cut_right(52.0), 11.0, 400, c.dim);
        if page > 0 {
            if interactive {
                ui.icon_button(foot.cut_right(26.0), g::LEFT, "上一页", Act::FencePage(i, false));
            } else {
                ui.p.icon(g::LEFT, foot.cut_right(26.0), 15.0, c.dim);
            }
        }
    }
    let location = zone.root().and_then(|s| Path::new(s).file_name()?.to_str()).unwrap_or(if zone.root().is_some() { "目录" } else { "快捷方式" });
    ui.text(&format!("{} 项  ·  {}", entries.len(), location), foot, 11., 400, c.dim);
    if !zone.locked {
        for d in [11.0, 16.0] {
            ui.p.line((a.right() + 1.0 - d, foot.bottom() - 6.0), (a.right() + 1.0, foot.bottom() - 6.0 - d), 1.1, c.dim);
        }
    }
    if entries.is_empty() {
        ui.center(if zone.root().is_some() { "拖入文件以复制到目录" } else { "拖入文件或文件夹以添加快捷方式" }, a, 12.0, 400, c.dim);
    }
    let (w, h) = (a.w / cols as f32, a.h / rows as f32);
    for (j, path) in entries.iter().skip(page * per).take(per).enumerate() {
        let cell = rect(a.x + (j % cols) as f32 * w, a.y + (j / cols) as f32 * h, w, h);
        let p = Path::new(path);
        let real = p.file_name().unwrap_or_default().to_string_lossy();
        let alias = zone.display_names.get(path).filter(|s| !s.trim().is_empty());
        let name = alias.map_or(real.as_ref(), String::as_str);
        let size = icon.min(cell.h - LABEL_HEIGHT - 8.);
        let badge = rect(cell.cx() - size / 2., cell.cy() - (size + LABEL_HEIGHT + 4.) / 2., size, size);
        ui.p.fill(badge, 8., c.track);
        match badge_for(p, st.fence_meta.get(path).map(|m| m.is_dir).or_else(|| st.fence_dirs.get(path).copied())) {
            Badge::Folder => ui.p.icon(g::FOLDER, badge, 19., c.accent),
            Badge::File => ui.p.icon(g::FILE, badge, 17., c.accent),
            Badge::Extension(ext) => ui.center(&ext, badge, if ext.len() > 3 { 9. } else { 10.5 }, 650, c.text),
        }
        let r = rect(cell.x + 4., badge.bottom() + 4., w - 8., LABEL_HEIGHT);
        let text = label(name, r.w, |s| ui.p.measure(s, LABEL_SIZE, 500));
        let mut lines = ui.p.shared().filename_lines(&text, LABEL_SIZE, 500, r.w);
        let mut row = r;
        if lines.len() > 1 {
            ui.center(&lines.remove(0), row.cut_top(LABEL_HEIGHT / 2.), LABEL_SIZE, 500, c.text);
        }
        ui.center(&lines.concat(), row.cut_top(LABEL_HEIGHT / 2.), LABEL_SIZE, 500, c.text);
        if interactive {
            let tip = if alias.is_some() { format!("{name}\n{real}") } else { name.to_string() };
            ui.spot(cell, name, 8., Act::Url(path.clone())).tip = Some(tip);
        }
    }
}

// create_new is atomic, including when source and destination refer to the same file.
fn copy_into(src: &Path, folder: &Path) -> std::io::Result<()> {
    let name = src.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    if src.is_dir() {
        crate::migration::prepare(src.to_owned(), folder.join(name)).map_err(std::io::Error::other)?;
        Ok(())
    } else {
        crate::migration::copy_file(src, &folder.join(name))
    }
}

impl App {
    pub fn scan_folders(&mut self) {
        if !self.st.cfg.fences.enabled {
            self.st.folders.clear();
            self.st.fence_dirs.clear();
            self.st.fence_meta.clear();
            return;
        }
        self.after(Tick::Folders, 5000);
        if self.folder_scan {
            return;
        }
        let paths: std::collections::HashSet<_> = self.st.cfg.fences.zones.iter().filter_map(|z| z.root().map(str::to_owned)).collect();
        let refs: Vec<_> = self.st.cfg.fences.zones.iter().flat_map(|z| z.folder_paths.iter().chain(&z.entries)).cloned().collect();
        if paths.is_empty() && refs.is_empty() {
            self.st.folders.clear();
            self.st.fence_dirs.clear();
            self.st.fence_meta.clear();
            return;
        }
        self.folder_scan = true;
        let link = self.link.clone();
        util::thread("fence-folders", move || {
            let mut folders = std::collections::HashMap::new();
            for path in paths {
                let mut entries: Vec<_> =
                    std::fs::read_dir(&path).into_iter().flatten().flatten().filter(|e| !e.file_name().eq_ignore_ascii_case("desktop.ini")).map(|e| e.path().to_string_lossy().into_owned()).collect();
                entries.sort();
                folders.insert(path, entries);
            }
            let mut dirs = HashMap::new();
            let mut meta = HashMap::new();
            for p in refs.into_iter().chain(folders.values().flatten().cloned()) {
                let md = std::fs::metadata(&p).ok();
                let is_dir = md.as_ref().map_or_else(|| Path::new(&p).is_dir(), |m| m.is_dir());
                let modified = md.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                dirs.insert(p.clone(), is_dir);
                meta.insert(p, FenceEntryMeta { is_dir, modified });
            }
            link.send(Msg::Folders(folders, dirs, meta));
        });
    }
    pub fn fence_drop(&mut self, h: isize, files: &[String]) -> bool {
        let Some(i) = self.widgets.fence(h) else { return false };
        let Some(zone) = self.st.cfg.fences.zones.get(i) else { return true };
        if files.is_empty() {
            return true;
        }
        if let Some(path) = zone.root().map(str::to_owned) {
            let files = files.to_vec();
            let link = self.link.clone();
            util::thread("fence-copy", move || {
                let count = files.iter().filter(|p| copy_into(Path::new(p), Path::new(&path)).is_ok()).count();
                link.send(Msg::CopiedIntoFence(count, files.len() - count));
            });
        } else {
            self.set(|c| {
                let refs = &mut c.fences.zones[i].entries;
                for file in files {
                    if !refs.iter().any(|p| p.eq_ignore_ascii_case(file)) {
                        refs.push(file.clone());
                    }
                }
            });
        }
        true
    }
    pub fn add_fence(&mut self) {
        self.open(What::Project(crate::project::Panel::New(None)), None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dotted_directory_wins_over_file_extension() {
        let dir = std::env::temp_dir().join(new_zone("folder").id + ".01");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(badge_for(&dir, None), Badge::Folder);
        assert_eq!(badge_for(&dir, Some(true)), Badge::Folder);
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(badge_for(Path::new("image.jpg"), Some(false)), Badge::Extension("JPG".into()));
        assert_eq!(badge_for(Path::new("LICENSE"), Some(false)), Badge::File);
    }

    #[test]
    fn genie_animation_samples_pinch_height_opacity_and_wave_stagger() {
        let expanded = 380.0;
        let f0 = sample_genie(StowDirection::Stow, 0.0, expanded, STOW_HEIGHT, false);
        let fmid = sample_genie(StowDirection::Stow, 0.45, expanded, STOW_HEIGHT, false);
        let f1 = sample_genie(StowDirection::Stow, 1.0, expanded, STOW_HEIGHT, false);
        assert_eq!(f0.height, expanded);
        assert_eq!(f0.bottom_inset_ratio, 0.0);
        assert_eq!(f0.content_opacity, 1.0);
        assert!(!f0.settled);

        assert!(fmid.height < expanded && fmid.height > STOW_HEIGHT);
        assert!(fmid.bottom_inset_ratio >= 0.08 && fmid.bottom_inset_ratio <= 0.14, "pinch={}", fmid.bottom_inset_ratio);
        assert!(fmid.content_opacity > 0.1 && fmid.content_opacity < 0.8);
        assert!(fmid.content_scale_y > 0.15 && fmid.content_scale_y < 0.85);
        assert!(!fmid.settled);

        assert_eq!(f1.height, STOW_HEIGHT);
        assert_eq!(f1.bottom_inset_ratio, 0.0);
        assert_eq!(f1.content_opacity, 0.0);
        assert!(f1.settled);

        // Expand runs along the reverse curve cleanly back to expanded_h.
        let e0 = sample_genie(StowDirection::Expand, 0.0, expanded, STOW_HEIGHT, false);
        let emid = sample_genie(StowDirection::Expand, 0.45, expanded, STOW_HEIGHT, false);
        let e1 = sample_genie(StowDirection::Expand, 1.0, expanded, STOW_HEIGHT, false);
        assert_eq!(e0.height, STOW_HEIGHT);
        assert!(emid.height > STOW_HEIGHT && emid.height < expanded);
        assert!(emid.bottom_inset_ratio >= 0.08 && emid.bottom_inset_ratio <= 0.14);
        assert_eq!(e1.height, expanded);
        assert_eq!(e1.content_opacity, 1.0);
        assert!(e1.settled);

        // Reduced motion jumps immediately to settled target.
        let red = sample_genie(StowDirection::Stow, 0.1, expanded, STOW_HEIGHT, true);
        assert!(red.settled);
        assert_eq!(red.height, STOW_HEIGHT);

        // Wave stagger orders top-to-bottom, left-to-right at 35ms intervals.
        let rects = vec![
            (0, rect(2840.0, 808.0, 480.0, 270.0)),
            (1, rect(2840.0, 48.0, 480.0, 360.0)),
            (2, rect(40.0, 48.0, 480.0, 410.0)),
            (3, rect(40.0, 908.0, 480.0, 520.0)),
        ];
        assert_eq!(wave_stagger_order(&rects), vec![(2, 0), (1, 35), (0, 70), (3, 105)]);
    }

    #[test]
    fn marquee_overflow_progression_zero_when_fitting_and_hover_pause() {
        // Non-overflowing title always stays at 0 and inactive.
        let fit = sample_marquee(140.0, 220.0, 2.5, false, true);
        assert_eq!(fit.offset, 0.0);
        assert!(!fit.active);

        // Overflowing title pauses at start (t=0.0..1.2s), scrolls at 36 DIP/s, pauses at end, and reverses.
        let m0 = sample_marquee(400.0, 220.0, 0.0, false, true);
        assert_eq!(m0.offset, 0.0);
        assert!(m0.active);
        let m1 = sample_marquee(400.0, 220.0, 1.0, false, true);
        assert_eq!(m1.offset, 0.0);
        let m2 = sample_marquee(400.0, 220.0, 2.5, false, true);
        assert!((m2.offset - (1.3 * MARQUEE_SPEED_DIP_S)).abs() < 0.05);
        assert!(m2.offset > 40.0 && m2.offset < 180.0);

        // Hover pauses active advancement.
        let paused = sample_marquee(400.0, 220.0, 2.5, true, true);
        assert!(!paused.active);
        assert_eq!(paused.offset, m2.offset);
    }

    #[test]
    fn sort_entries_respects_name_modified_and_kind() {
        let mut z = new_zone("Sort");
        let mut list = vec!["C:\\b.zip".into(), "C:\\folder_a".into(), "C:\\a.docx".into()];
        let mut meta = HashMap::new();
        meta.insert("C:\\b.zip".into(), FenceEntryMeta { is_dir: false, modified: 300 });
        meta.insert("C:\\folder_a".into(), FenceEntryMeta { is_dir: true, modified: 100 });
        meta.insert("C:\\a.docx".into(), FenceEntryMeta { is_dir: false, modified: 200 });
        let dirs = HashMap::new();

        z.sort = FenceSort::Name;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\folder_a", "C:\\a.docx", "C:\\b.zip"]);

        z.sort = FenceSort::Modified;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\b.zip", "C:\\a.docx", "C:\\folder_a"]);

        z.sort = FenceSort::Kind;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\folder_a", "C:\\a.docx", "C:\\b.zip"]);
    }

    #[test]
    fn centered_labels_fit_two_lines_at_fractional_dpi() {
        let measure = |s: &str| s.chars().count() as f32 * 10.;
        assert_eq!(label("short", 100., measure), "short");
        assert_eq!(label("Demo_v1.2_Setup.exe", 150., measure), "Demo_v1.2_\nSetup.exe");
        assert_eq!(label("App_Build_Source.zip", 190., measure), "App_Build_\nSource.zip");
        assert_eq!(label("26-12-示例-测试项目", 100., measure), "26-12-示例-\n测试项目");
        for dpi in (96..=288).step_by(12) {
            let k = dpi as f32 / 96.;
            for (width, height, icon) in [(MIN_W, MIN_H, 44.), (480., 346., 32.), (480., 480., 32.)] {
                let area = rect(0., 0., (width * k).ceil() / k - 16., (height * k).ceil() / k - HEADER - 30.);
                let (cols, rows) = grid(area, icon);
                let h = area.h / rows as f32;
                assert!(area.w / cols as f32 >= 124.);
                assert!(h >= icon.min(h - LABEL_HEIGHT - 8.) + LABEL_HEIGHT + 8.);
            }
        }
    }

    #[test]
    fn native_labels_and_wrapped_tips_on_all_materials() -> windows::core::Result<()> {
        use smooth_core::config::{MaterialMode, MaterialTheme};
        use windows::Win32::System::WinRT::*;
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = smooth_compose::Gfx::new()?;
        let mut st = crate::render::demo(true, None, None);
        let ctx = Ctx { monitor: 1, apps: 0, w: 1200., h: 900. };
        let mut zone = new_zone("Demo");
        let path = "LongDirectory".repeat(12) + ".01";
        let alias = "26-12-示例-项目名称";
        zone.folder_paths.push(path.clone());
        zone.display_names.insert(path.clone(), alias.into());
        st.fence_dirs.insert(path.clone(), true);
        st.cfg.fences.zones = vec![zone];
        for &material in MaterialTheme::ALL {
            st.cfg.bar.material_mode = MaterialMode::Manual(material);
            for step in 0..=8 {
                let scale = 1. + step as f32 * 0.25;
                let stride = (320. * scale) as u32;
                let pixels = gfx.offscreen(stride, (160. * scale) as u32, scale, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui, 0);
                    let stow_spot = ui.out.spots.iter().find(|s| s.label == "收纳为横条").unwrap();
                    assert_eq!(stow_spot.tip.as_deref(), Some("收纳为横条"));
                    let spot = ui.out.spots.iter().find(|s| s.label == alias).unwrap();
                    assert_eq!(spot.tip.as_deref(), Some(format!("{alias}\n{path}").as_str()));
                })?;
                // Header + inset = 46, row height = 86, label starts at y=89.
                for y in [89., 107.] {
                    let ink = ((y * scale) as u32..((y + 18.) * scale) as u32).any(|row| ((12. * scale) as u32..(156. * scale) as u32).any(|x| pixels[((row * stride + x) * 4 + 3) as usize] > 64));
                    assert!(ink, "no label ink at {y}, {scale}x, {material:?}");
                }
                let tip = What::FenceTip(format!("{alias}\n{path}"));
                let (w, h) = crate::views::size(&st, &gfx.shared, ctx, &tip);
                assert!(w <= 466. && h > 54., "tooltip {w} x {h}");
                let lines = gfx.shared.filename_lines(&path, 12.5, 400, w - 24.);
                assert!(lines.len() >= 3);
                assert_eq!(lines.concat(), path);
                gfx.offscreen((w * scale).ceil() as u32, (h * scale).ceil() as u32, scale, |p| crate::views::draw(&mut Ui::new(p, &st, ctx), &tip))?;
            }
        }
        Ok(())
    }

    #[test]
    fn dragging_never_moves_or_overwrites() {
        let root = std::env::temp_dir().join(new_zone("careydesk-copy").id);
        let dest = root.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let src = root.join("file.txt");
        std::fs::write(&src, "original").unwrap();
        copy_into(&src, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "original");
        std::fs::write(&src, "edited").unwrap();
        assert!(copy_into(&src, &dest).is_err());
        assert!(copy_into(&src, &root).is_err());
        assert_eq!(std::fs::read_to_string(dest.join("file.txt")).unwrap(), "original");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "edited");
        std::fs::remove_file(src).unwrap();
        std::fs::remove_file(dest.join("file.txt")).unwrap();
        std::fs::remove_dir(dest).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
