//! Desktop project directories and shortcuts. Drops copy, never move.
use crate::{
    app::{App, Tick},
    jobs::Msg,
    state::*,
    ui::*,
};
use smooth_core::{
    config::{Config, DesktopFenceZone as Zone},
    rect, Rect,
};
use smooth_platform::util;
use std::{path::Path, rc::Rc};

pub const HEADER: f32 = 44.0;
pub const MIN_W: f32 = 264.0;
pub const MIN_H: f32 = 156.0;
pub fn new_zone(title: &str) -> Zone {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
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
    ui.text("重命名分区", r.cut_top(32.0), 15.0, 600, ui.c.text);
    ui.field(r.cut_top(38.0), Field::FenceName, "分区名称", None, 14.0);
    let mut row = r.cut_bottom(34.0);
    ui.button(row.cut_right(90.0), None, "保存", Kind::Primary, Act::Submit(Field::FenceName));
    ui.button(row.cut_right(90.0), None, "取消", Kind::Quiet, Act::Close);
}
pub fn trigger(width: f32) -> Rect {
    rect(width - 136.0, 6.0, 32.0, 32.0)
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

pub fn draw(ui: &mut Ui, i: usize) {
    let (st, c) = (ui.st, crate::tactile3d::palette(ui.st.material()));
    ui.c = c;
    let Some(zone) = st.cfg.fences.zones.get(i) else { return };
    let mut a = ui.p.area();
    let mut head = a.cut_top(HEADER).inset(8.0, 0.0);
    let menu = head.cut_right(32.0).center(32.0, 32.0);
    ui.icon_button(menu, g::SETTINGS, "分区设置", Act::Open(What::Project(crate::project::Panel::Settings(i))));
    ui.icon_button(head.cut_right(32.).center(32., 32.), g::ADD, "新建子文件夹", Act::Open(What::Project(crate::project::Panel::Child(i))));
    ui.icon_button(head.cut_right(32.0).center(32.0, 32.0), if zone.locked { g::LOCK } else { g::PIN }, if zone.locked { "解锁位置" } else { "锁定位置" }, change(i, |z| z.locked ^= true));
    if st.cfg.converter.ring_enabled {
        head.cut_right(32.0);
        ui.icon_button(trigger(a.w), g::PICTURE, "拖入图片转换", Act::Open(What::Convert));
    }
    ui.p.icon(if zone.collapsed { g::RIGHT } else { g::DOWN }, head.cut_left(26.0), 12.0, c.dim);
    ui.text(&zone.title, head, 14.0, 600, c.text);
    if zone.collapsed {
        return;
    }
    ui.p.line((14.0, a.y), (a.right() - 14.0, a.y), 1.0, c.track);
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
            ui.icon_button(foot.cut_right(26.0), g::RIGHT, "下一页", Act::FencePage(i, true));
        } else {
            foot.cut_right(26.0);
        }
        ui.center(&format!("{}/{}", page + 1, pages), foot.cut_right(52.0), 11.0, 400, c.dim);
        if page > 0 {
            ui.icon_button(foot.cut_right(26.0), g::LEFT, "上一页", Act::FencePage(i, false));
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
        match badge_for(p, st.fence_dirs.get(path).copied()) {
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
        let tip = if alias.is_some() { format!("{name}\n{real}") } else { name.to_string() };
        ui.spot(cell, name, 8., Act::Url(path.clone())).tip = Some(tip);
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
            let dirs = refs
                .into_iter()
                .chain(folders.values().flatten().cloned())
                .map(|p| {
                    let is_dir = Path::new(&p).is_dir();
                    (p, is_dir)
                })
                .collect();
            link.send(Msg::Folders(folders, dirs));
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
