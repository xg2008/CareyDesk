//! Physical projects and the legacy reference-only zones share a desktop view.
use crate::{
    app::{file, App, Tick},
    fences::new_zone,
    jobs::Msg,
    migration::{self, Verified},
    pick::Purpose,
    state::{Act, Field, State, What},
    ui::*,
};
use smooth_core::config::{DesktopFenceZone as Zone, FencesCfg};
use smooth_platform::{apps, util};
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::Win32::UI::Shell::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Panel {
    New(Option<(usize, String)>),
    Child(usize),
    Settings(usize),
    Targets(usize, String),
    Mode(usize, String, usize),
}
#[derive(Debug, Clone)]
pub enum Action {
    Copy(String),
    Transfer(usize, String, usize, bool),
}
fn show(p: Panel) -> Act {
    Act::Open(What::Project(p))
}
impl Panel {
    pub fn size(&self, st: &State) -> (f32, f32) {
        match self {
            Self::New(_) | Self::Child(_) => (380., 164.),
            Self::Settings(_) => (464., 344.),
            Self::Targets(..) => (440., 146. + st.cfg.fences.zones.len().saturating_sub(1) as f32 * 48.),
            Self::Mode(..) => (460., 224.),
        }
    }
    pub fn draw(&self, ui: &mut Ui) {
        let mut r = ui.p.area().inset(20., 16.);
        let zones = &ui.st.cfg.fences.zones;
        let title = match self {
            Self::New(_) => "新建项目分区",
            Self::Child(_) => "新建子文件夹",
            Self::Settings(_) => "分区设置",
            Self::Targets(..) => "转移到其他分区",
            Self::Mode(..) => "选择转移方式",
        };
        let mut head = r.cut_top(36.);
        ui.icon_button(head.cut_right(32.), g::CLOSE, "关闭", Act::Close);
        ui.text(title, head, 16., 650, ui.c.text);
        match self {
            Self::Child(_) | Self::New(_) => {
                r.cut_top(4.);
                ui.field(r.cut_top(38.), Field::FenceName, if matches!(self, Self::Child(_)) { "子文件夹名称" } else { "项目名称，留空自动命名" }, None, 14.);
                let mut row = r.cut_bottom(34.);
                ui.button(row.cut_right(96.), Some(g::ADD), "创建", Kind::Primary, Act::Submit(Field::FenceName));
                ui.button(row.cut_right(88.), None, "取消", Kind::Quiet, Act::Close);
            }
            Self::Settings(i) => {
                let Some(z) = zones.get(*i) else { return };
                let path = z.root().unwrap_or("");
                ui.text(&z.title, r.cut_top(26.), 14., 600, ui.c.text);
                ui.text(if path.is_empty() { "快捷分区 · 请先选择物理目录" } else { path }, r.cut_top(28.), 12.5, 400, ui.c.dim);
                r.cut_top(8.);
                let cells = r.cut_top(36.).columns(2, 8.);
                ui.button(cells[0], Some(g::EDIT), "重命名分区", Kind::Normal, Act::Open(What::RenameFence(*i)));
                ui.button(cells[1], Some(g::ADD), "新建子文件夹", Kind::Normal, show(Self::Child(*i)));
                r.cut_top(8.);
                if !path.is_empty() {
                    let cells = r.cut_top(36.).columns(2, 8.);
                    ui.button(cells[0], Some(g::COPY), "复制物理路径", Kind::Normal, Act::Project(Action::Copy(path.into())));
                    ui.button(cells[1], Some(g::FOLDER), "在文件管理器中打开", Kind::Normal, Act::Url(path.into()));
                }
                r.cut_top(8.);
                ui.text("更改物理存放位置", r.cut_top(32.), 13., 600, ui.c.text);
                if z.storage_root.is_some() {
                    ui.button(r.cut_top(36.), None, "A   安全迁移至所选文件夹内，校验后旧目录进回收站", Kind::Primary, Act::Browse(Purpose::MoveRoot(z.id.clone(), true)));
                    r.cut_top(8.);
                }
                ui.button(r.cut_top(36.), None, "B   仅切换到所选目录，保留旧文件", Kind::Normal, Act::Browse(Purpose::MoveRoot(z.id.clone(), false)));
            }
            Self::Targets(i, path) => {
                ui.text(path, r.cut_top(30.), 12., 400, ui.c.dim);
                for (j, z) in zones.iter().enumerate().filter(|(j, _)| j != i) {
                    ui.button(r.cut_top(40.), Some(g::FOLDER), &format!("{}    {}", z.title, z.root().unwrap_or("快捷绑定")), Kind::Normal, show(Self::Mode(*i, path.clone(), j)));
                    r.cut_top(8.);
                }
                ui.button(r.cut_top(38.), Some(g::ADD), "新建项目分区并移入", Kind::Primary, show(Self::New(Some((*i, path.clone())))));
            }
            Self::Mode(i, path, j) => {
                let Some(z) = zones.get(*j) else { return };
                let same = zones.get(*i).and_then(|src| src.root()).zip(z.root()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
                ui.text(&format!("移入  {}", z.title), r.cut_top(30.), 14., 600, ui.c.text);
                ui.text(z.root().unwrap_or("快捷分区"), r.cut_top(28.), 12., 400, ui.c.dim);
                if z.storage_root.is_some() && !same {
                    ui.button(r.cut_top(38.), None, "安全迁移 · 复制校验后源目录进回收站", Kind::Primary, Act::Project(Action::Transfer(*i, path.clone(), *j, true)));
                    r.cut_top(8.);
                }
                ui.button(r.cut_top(38.), None, "仅快捷绑定 · 不移动原文件", Kind::Normal, Act::Project(Action::Transfer(*i, path.clone(), *j, false)));
            }
        }
    }
}

pub fn desktop() -> Result<PathBuf, String> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).map(util::take).map(PathBuf::from).map_err(|e| e.to_string()) }
}
fn base(f: &FencesCfg) -> Result<PathBuf, String> {
    f.default_project_fence_root.clone().map_or_else(desktop, Ok)
}
pub fn clean_name(name: &str) -> String {
    name.split(['.', '-']).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', '/', ':', '?', '*', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(name.split('.').next().unwrap_or_default().to_ascii_uppercase().as_str(), "NUL" | "CON" | "PRN" | "AUX")
}
fn create(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = clean_name(name);
    if !valid_name(&name) {
        return Err("请填写有效的文件夹名称".into());
    }
    for n in 1..10000 {
        let p = parent.join(if n == 1 { name.to_string() } else { format!("{name} ({n})") });
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{} · {e}", p.display())),
        }
    }
    Err("同名文件夹过多".into())
}
fn create_zone(f: &FencesCfg, name: &str) -> Result<Zone, String> {
    let p = create(&base(f)?, if name.is_empty() { "新建项目" } else { name })?;
    let mut z = new_zone(&p.file_name().unwrap().to_string_lossy());
    if f.desktop_links {
        if let Err(e) = add_link(&mut z, &p) {
            let _ = fs::remove_dir(&p);
            return Err(e);
        }
    }
    z.storage_root = Some(p);
    Ok(z)
}
fn add_link(z: &mut Zone, p: &Path) -> Result<(), String> {
    let desk = desktop()?;
    if z.desktop_link.is_some() || p.parent() == Some(desk.as_path()) {
        return Ok(());
    }
    let name = p.file_name().ok_or("项目名无效")?.to_string_lossy();
    for n in 1..10000 {
        let link = desk.join(if n == 1 { format!("{name}.lnk") } else { format!("{name} ({n}).lnk") });
        if link.exists() {
            continue;
        }
        let tmp = desk.join(format!(".{}.lnk", new_zone("link").id));
        apps::write_link(&tmp, &p.to_string_lossy(), "", "CareyDesk 项目").map_err(|e| e.to_string())?;
        let result = unsafe { windows::Win32::Storage::FileSystem::MoveFileW(&windows::core::HSTRING::from(tmp.as_os_str()), &windows::core::HSTRING::from(link.as_os_str())) };
        if let Err(e) = result {
            let _ = fs::remove_file(tmp);
            return Err(e.to_string());
        }
        z.desktop_link = Some(link);
        return Ok(());
    }
    Err("同名快捷方式过多".into())
}
fn transfer(f: &mut FencesCfg, i: usize, j: usize, path: &str, new: &str) -> Result<(), String> {
    if i == j || i >= f.zones.len() || j >= f.zones.len() {
        return Err("目标分区已变化".into());
    }
    let src = &mut f.zones[i];
    for list in [&mut src.entries, &mut src.folder_paths] {
        list.retain(|p| !p.eq_ignore_ascii_case(path));
    }
    if src.root().is_some_and(|root| Path::new(path).parent() == Some(Path::new(root))) && path == new {
        src.excluded.push(path.into());
    }
    let alias = src.display_names.remove(path);
    let dst = &mut f.zones[j];
    if let Some(label) = alias {
        dst.display_names.insert(new.into(), label);
    }
    dst.excluded.retain(|p| !p.eq_ignore_ascii_case(new));
    dst.bind_folder(new.into());
    Ok(())
}
fn rebase(f: &mut FencesCfg, old: &Path, new: &Path) {
    let rebased = |p: &Path| p.strip_prefix(old).ok().map(|rel| if rel.as_os_str().is_empty() { new.to_owned() } else { new.join(rel) });
    for z in &mut f.zones {
        for (path, label) in std::mem::take(&mut z.display_names) {
            let key = rebased(Path::new(&path)).map(|p| p.display().to_string()).unwrap_or(path);
            z.display_names.insert(key, label);
        }
        for p in z.entries.iter_mut().chain(&mut z.folder_paths).chain(&mut z.excluded).chain(z.folder_path.iter_mut()) {
            if let Some(dest) = rebased(Path::new(p)) {
                *p = dest.display().to_string();
            }
        }
        if let Some(dest) = z.storage_root.as_deref().and_then(rebased) {
            z.storage_root = Some(dest);
        }
    }
}
fn sync_links(old: &FencesCfg, new: &FencesCfg) -> Result<(), String> {
    for (a, b) in old.zones.iter().zip(&new.zones) {
        if a.storage_root == b.storage_root {
            continue;
        }
        if let (Some(link), Some(root)) = (&a.desktop_link, &b.storage_root) {
            if link.parent() != Some(&desktop()?) || link.extension().is_none_or(|x| x != "lnk") {
                return Err("桌面快捷方式路径无效".into());
            }
            if link.exists() && !apps::link_target(&link.to_string_lossy()).as_deref().zip(a.root()).is_some_and(|(p, q)| migration::same(Path::new(p), Path::new(q))) {
                return Err(format!("快捷方式已被修改 · {}", link.display()));
            }
            let tmp = link.with_file_name(format!(".{}.lnk", new_zone("link").id));
            apps::write_link(&tmp, &root.to_string_lossy(), "", "CareyDesk 项目").map_err(|e| e.to_string())?;
            fs::rename(&tmp, link).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
pub struct Prepared {
    before: FencesCfg,
    after: FencesCfg,
    copy: Option<Verified>,
}
impl App {
    pub fn submit_project(&mut self, p: Panel, text: &str) {
        let name = text.trim();
        let result = (|| -> Result<(), String> {
            match p {
                Panel::Child(i) => {
                    let z = self.st.cfg.fences.zones.get(i).ok_or("分区已变化")?;
                    let root = z.root().ok_or("请先在分区设置中选择物理目录")?;
                    let child = create(Path::new(root), name)?;
                    self.set(|c| {
                        c.fences.zones[i].bind_folder(child.display().to_string());
                    });
                    self.close(true);
                    self.after(Tick::Folders, 0);
                }
                Panel::New(from) => {
                    let z = create_zone(&self.st.cfg.fences, name)?;
                    let j = self.st.cfg.fences.zones.len();
                    self.set(|c| {
                        c.fences.enabled = true;
                        c.fences.zones.push(z);
                    });
                    self.close(true);
                    if let Some((i, path)) = from {
                        self.open(What::Project(Panel::Mode(i, path, j)), None, None);
                    }
                }
                _ => (),
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.say("创建失败", &e);
        }
    }
    pub fn project_action(&mut self, a: Action) {
        match a {
            Action::Copy(s) => {
                if self.copy(&s) {
                    self.say("已复制物理路径", &s);
                } else {
                    self.say("剪贴板不可用", "");
                }
            }
            Action::Transfer(i, path, j, physical) => {
                let mut after = self.st.cfg.fences.clone();
                let src = PathBuf::from(&path);
                let mut dest = src.clone();
                let same_root = after.zones.get(i).and_then(|z| z.root()).zip(after.zones.get(j).and_then(|z| z.root())).is_some_and(|(a, b)| migration::same(Path::new(a), Path::new(b)));
                if physical && !same_root {
                    if let (Some(root), Some(name)) = (after.zones.get(j).and_then(|z| z.storage_root.as_ref()), src.file_name()) {
                        if !src.parent().is_some_and(|p| migration::same(p, root)) && !migration::same(&src, &root.join(name)) {
                            dest = root.join(name);
                        }
                    }
                }
                if let Err(e) = transfer(&mut after, i, j, &path, &dest.to_string_lossy()) {
                    return self.say("转移失败", &e);
                }
                let physical = src != dest;
                if physical {
                    rebase(&mut after, &src, &dest);
                }
                self.apply_project(after, physical.then_some((src, dest)));
            }
        }
    }
    pub fn move_project(&mut self, id: &str, target: PathBuf, migrate: bool) {
        let mut after = self.st.cfg.fences.clone();
        let Some(i) = after.zones.iter().position(|z| z.id == id) else { return };
        if !target.is_dir() || (!migrate && target.parent().is_none()) {
            return self.say("请选择具体的项目文件夹", "");
        }
        if migrate {
            let Some(old) = after.zones[i].storage_root.clone() else { return };
            let Some(name) = old.file_name() else { return };
            let new = target.join(name);
            rebase(&mut after, &old, &new);
            self.apply_project(after, Some((old, new)));
        } else {
            let z = &mut after.zones[i];
            if let Some(old) = z.root().map(PathBuf::from) {
                z.folder_paths.retain(|p| !Path::new(p).starts_with(&old));
                z.excluded.retain(|p| !Path::new(p).starts_with(&old));
                z.display_names.retain(|p, _| !Path::new(p).starts_with(&old));
            }
            z.storage_root = Some(target);
            z.folder_path = None;
            self.apply_project(after, None);
        }
    }
    fn apply_project(&mut self, after: FencesCfg, paths: Option<(PathBuf, PathBuf)>) {
        let before = self.st.cfg.fences.clone();
        self.close(false);
        if let Some((old, new)) = paths {
            let protected =
                [desktop().ok(), Some(util::data_dir()), std::env::current_exe().ok(), std::env::var_os("USERPROFILE").map(PathBuf::from), std::env::var_os("SystemRoot").map(PathBuf::from)];
            if !old.is_dir() || old.parent().is_none() || protected.iter().flatten().any(|p| p.ancestors().any(|d| migration::same(d, &old))) {
                return self.say("无法迁移", "请选择独立的项目目录");
            }
            let link = self.link.clone();
            self.say("正在复制并校验", &old.display().to_string());
            util::thread("project-transfer", move || {
                link.send(Msg::Migrated(migration::prepare(old, new).map(|copy| Prepared { before, after, copy: Some(copy) })));
            });
        } else {
            self.complete_project(Ok(Prepared { before, after, copy: None }));
        }
    }
    pub fn complete_project(&mut self, r: Result<Prepared, String>) {
        let result = r.and_then(|Prepared { before, mut after, copy }| {
            if self.st.cfg.fences != before {
                return Err("分区已变化，已保留原目录及副本".into());
            }
            if let Some(v) = &copy {
                v.verify()?;
            }
            if after.desktop_links {
                for (old, new) in before.zones.iter().zip(&mut after.zones) {
                    if old.storage_root != new.storage_root && new.desktop_link.is_none() {
                        if let Some(target) = new.storage_root.clone() {
                            add_link(new, &target)?;
                        }
                    }
                }
            }
            let mut cfg = self.st.cfg.clone();
            cfg.fences = after.clone();
            cfg.repair();
            let path = file("config.toml");
            cfg.save(&path).map_err(|e| e.to_string())?;
            if let Err(e) = sync_links(&before, &after) {
                let _ = sync_links(&after, &before);
                self.st.cfg.save(&path).map_err(|err| format!("{e} · 恢复配置失败 {err}"))?;
                return Err(e);
            }
            self.set(|c| *c = cfg);
            if let Some(v) = copy {
                v.recycle()?;
            }
            Ok(())
        });
        self.st.folders.clear();
        self.st.fence_dirs.clear();
        self.st.fence_meta.clear();
        self.after(Tick::Folders, 0);
        match result {
            Ok(()) => self.say("项目分区已更新", ""),
            Err(e) => self.say("项目操作未完成", &e),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_defaults_duplicate_and_transfer() {
        let mut f = FencesCfg::default();
        assert_eq!(base(&f).unwrap(), desktop().unwrap());
        let dir = std::env::temp_dir().join(new_zone("project-test").id);
        fs::create_dir(&dir).unwrap();
        f.default_project_fence_root = Some(dir.clone());
        f.zones.push(create_zone(&f, "Alpha").unwrap());
        f.zones.push(create_zone(&f, "Alpha").unwrap());
        assert_eq!(f.zones[1].title, "Alpha (2)");
        assert!(create(&dir, "..").is_err());
        assert_eq!(clean_name("  --.Demo.1..-- 02 .- "), "Demo-1-02");
        assert_eq!(create_zone(&f, " A.1.0 ").unwrap().title, "A-1-0");
        assert_eq!(create(&dir, " -B...2-- ").unwrap(), dir.join("B-2"));
        let child = create(&dir.join("Alpha"), "child").unwrap().display().to_string();
        f.zones[0].bind_folder(child.clone());
        f.zones[0].display_names.insert(child.clone(), "label".into());
        transfer(&mut f, 0, 1, &child, &child).unwrap();
        assert!(f.zones[0].display_names.is_empty());
        assert!(f.zones[0].folder_paths.is_empty());
        assert_eq!(f.zones[1].folder_paths, [child.clone()]);
        rebase(&mut f, &dir.join("Alpha"), &dir.join("New"));
        assert_eq!(f.zones[1].display_names[&f.zones[1].folder_paths[0]], "label");
        assert_eq!(f.zones[1].folder_paths[0], dir.join("New").join("child").display().to_string());
        fs::remove_dir_all(dir).unwrap();
    }
}

// Journal only icons whose hidden bit was set here. Never unhide pre-hidden desktop files.
pub fn desktop_icons(f: Option<&FencesCfg>) {
    use smooth_core::store;
    use std::os::windows::fs::MetadataExt;
    use windows::{core::HSTRING, Win32::Storage::FileSystem::*};
    let Ok(desk) = desktop() else { return };
    let journal = file("project-icons.json");
    let previous: Vec<PathBuf> = store::load(&journal);
    let mut keep = vec![];
    if let Some(f) = f.filter(|f| f.enabled && f.dedup_desktop) {
        for z in &f.zones {
            for path in z.storage_root.iter().chain(&z.desktop_link).map(PathBuf::as_path).chain(z.folder_paths.iter().map(Path::new)) {
                if path.parent() != Some(&desk) || keep.iter().any(|p| p == path) {
                    continue;
                }
                let Ok(m) = path.symlink_metadata() else { continue };
                if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && (m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 == 0 || previous.iter().any(|p| p == path)) {
                    keep.push(path.to_owned());
                }
            }
        }
    }
    if previous.is_empty() && keep.is_empty() {
        return;
    }
    let set = |path: &Path, hide: bool| {
        if path.parent() != Some(&desk) {
            return true;
        }
        let Ok(m) = path.symlink_metadata() else { return !path.exists() };
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return true;
        }
        let old = m.file_attributes();
        let new = if hide { old | FILE_ATTRIBUTE_HIDDEN.0 } else { old & !FILE_ATTRIBUTE_HIDDEN.0 };
        old == new || unsafe { SetFileAttributesW(&HSTRING::from(path.as_os_str()), FILE_FLAGS_AND_ATTRIBUTES(new)).is_ok() }
    };
    for p in &previous {
        if !keep.contains(p) && !set(p, false) {
            keep.push(p.clone());
        }
    }
    if previous != keep && store::save(&journal, &keep).is_err() {
        return;
    }
    for p in keep {
        set(&p, true);
    }
}
