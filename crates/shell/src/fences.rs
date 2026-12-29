//! Desktop zones are views of a directory or a list of references. Never move originals.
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
    rect(width - 104.0, 6.0, 32.0, 32.0)
}

pub fn draw(ui: &mut Ui, i: usize) {
    let (st, c) = (ui.st, ui.c);
    let Some(zone) = st.cfg.fences.zones.get(i) else { return };
    let mut a = ui.p.area();
    let mut head = a.cut_top(HEADER).inset(8.0, 0.0);
    let menu = head.cut_right(32.0).center(32.0, 32.0);
    ui.icon_button(menu, g::SETTINGS, "管理分区", Act::Open(What::Menu(Menu::Fence(i))));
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
    let entries = match &zone.folder_path {
        None => zone.entries.as_slice(),
        Some(path) => st.folders.get(path).map_or(&[][..], Vec::as_slice),
    };
    let mut foot = a.cut_bottom(26.0).inset(14.0, 0.0);
    foot.cut_right(12.0);
    a = a.inset(8.0, 2.0);
    let icon = (zone.icon_size as f32).clamp(22.0, 44.0);
    let cols = (a.w / 74.0).floor().max(1.0) as usize;
    let rows = (a.h / (icon + 36.0)).floor().max(1.0) as usize;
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
    let kind = if zone.folder_path.is_some() { "目录" } else { "快捷方式" };
    ui.text(&format!("{kind}  ·  {} 项", entries.len()), foot, 11.0, 400, c.dim);
    if !zone.locked {
        for d in [11.0, 16.0] {
            ui.p.line((a.right() + 1.0 - d, foot.bottom() - 6.0), (a.right() + 1.0, foot.bottom() - 6.0 - d), 1.1, c.dim);
        }
    }
    if entries.is_empty() {
        ui.center(if zone.folder_path.is_some() { "拖入文件以复制到目录" } else { "拖入文件或文件夹以添加快捷方式" }, a, 12.0, 400, c.dim);
    }
    let (w, h) = (a.w / cols as f32, a.h / rows as f32);
    for (j, path) in entries.iter().skip(page * per).take(per).enumerate() {
        let cell = rect(a.x + (j % cols) as f32 * w, a.y + (j / cols) as f32 * h, w, h);
        let p = Path::new(path);
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_uppercase();
        let badge = rect(cell.cx() - icon / 2.0, cell.cy() - icon / 2.0 - 10.0, icon, icon);
        ui.p.fill(badge, 8.0, c.track);
        if ext.is_empty() || ext.len() > 4 {
            ui.p.icon(if ext.is_empty() { g::FOLDER } else { g::FILE }, badge, 17.0, c.accent);
        } else {
            ui.center(&ext, badge, if ext.len() > 3 { 9.0 } else { 10.5 }, 650, c.text);
        }
        // DirectWrite applies ellipsis in one layout pass, including during live resize.
        ui.center(&name, rect(cell.x + 3.0, badge.bottom() + 3.0, w - 6.0, 18.0), 11.5, 400, c.text);
        ui.spot(cell, &name, 8.0, Act::Url(path.clone()));
    }
}

// create_new is atomic, including when source and destination refer to the same file.
fn copy_into(src: &Path, folder: &Path) -> std::io::Result<()> {
    use std::{fs::File, io};
    let name = src.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut input = File::open(src)?;
    if !input.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut out = File::create_new(folder.join(name))?;
    io::copy(&mut input, &mut out)?;
    Ok(())
}

impl App {
    pub fn scan_folders(&mut self) {
        if !self.st.cfg.fences.enabled {
            self.st.folders.clear();
            return;
        }
        self.after(Tick::Folders, 5000);
        if self.folder_scan {
            return;
        }
        let paths: std::collections::HashSet<_> = self.st.cfg.fences.zones.iter().filter_map(|z| z.folder_path.clone()).collect();
        if paths.is_empty() {
            self.st.folders.clear();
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
            link.send(Msg::Folders(folders));
        });
    }
    pub fn fence_drop(&mut self, h: isize, files: &[String]) -> bool {
        let Some(i) = self.widgets.fence(h) else { return false };
        let Some(zone) = self.st.cfg.fences.zones.get(i) else { return true };
        if files.is_empty() {
            return true;
        }
        if let Some(path) = zone.folder_path.clone() {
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
        let z = new_zone(&format!("项目分区 {}", self.st.cfg.fences.zones.len() + 1));
        self.set(|c| {
            c.fences.enabled = true;
            c.fences.zones.push(z);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
