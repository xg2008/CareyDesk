//! The drawer is a single vertical list. Pins always refer to the dock.
use crate::{state::*, ui::*};
use smooth_core::{color::rgb, rect, Rect};
use smooth_platform::apps::App;
use std::borrow::Cow;
use std::collections::HashSet;

#[derive(Default)]
pub struct Drawer {
    /// Removing a running pin hides its current instances until they close or it is pinned again.
    pub removed: std::collections::HashMap<String, Vec<isize>>,
    pub only: bool,
    pub manage: bool,
    pub hover: Option<String>,
    pub pixels: i32,
}
#[derive(Clone)]
pub enum Action {
    Filter,
    Manage,
    Refresh,
    Move(String, String),
    Save,
}

pub const GROUPS: [&str; 7] = ["AI 与智能体", "浏览与沟通", "办公与文档", "影音与创作", "开发与效率", "CareyDesk 工具箱", "其他应用"];
fn category(name: &str) -> usize {
    let n = name.to_lowercase();
    let keys: [&[&str]; 6] = [
        &["t3 code", "t3code", "antigravity", "gemini", "codex", "chatgpt", "claude", "kiro", "careydock"],
        &["chrome", "edge", "firefox", "微信", "weixin", "wechat", "wecom", "飞书", "钉钉", "telegram", "dingtalk", "lark"],
        &["wps", "word", "excel", "ppt", "powerpoint", "notion", "obsidian", "pdf"],
        &["汽水", "网易云", "potplayer", "剪映", "photoshop", "figma", "music", "capcut"],
        &["vs code", "visual studio", "terminal", "终端", "powershell", "careyclash", "google drive", "网盘", "远程", "云端硬盘"],
        &["careyfiles", "careytaskmgr", "careyphoto", "careydisk", "careyclean"],
    ];
    if n == "ps" || n == "ps.exe" {
        return 3;
    }
    keys.iter().position(|set| set.iter().any(|k| n.contains(k))).unwrap_or(6)
}
pub fn useful(a: &App) -> bool {
    let name = a.name.to_lowercase();
    let exe = a.target.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    !name.trim().is_empty() && !["uninstall", "卸载", "帮助", "readme", "read me", "help", "说明文档", "自述文件"].iter().any(|s| name.contains(s)) && !exe.starts_with("unins")
}
pub fn groups(st: &State) -> Vec<String> {
    let mut names: Vec<_> = GROUPS.iter().map(|s| s.to_string()).collect();
    for s in st.cfg.bar.drawer_groups.values() {
        if !s.trim().is_empty() && !names.contains(s) {
            names.push(s.clone())
        }
    }
    names
}
// Both surfaces use the original app name for automatic classification, even after a display rename.
fn rank(st: &State, names: &[String], id: &str, name: &str) -> usize {
    st.cfg.bar.drawer_groups.get(id).and_then(|n| names.iter().position(|s| s == n)).unwrap_or_else(|| category(name))
}

pub fn group(st: &State, names: &[String], id: &str) -> usize {
    rank(st, names, id, &st.app_name(id))
}

pub fn reconcile(removed: &mut std::collections::HashMap<String, Vec<isize>>, tasks: &mut Vec<smooth_core::tasks::Task>) {
    removed.retain(|key, handles| tasks.iter().any(|t| !t.pinned && t.id == *key && t.windows.iter().any(|h| handles.contains(h))));
    tasks.retain(|t| !removed.contains_key(&t.id));
}
fn list(st: &State, only: bool) -> Vec<(String, Vec<&str>)> {
    let b = &st.cfg.bar;
    let names = groups(st);
    let mut rows: Vec<_> = names.iter().cloned().map(|s| (s, vec![])).collect();
    let pins: HashSet<_> = st.pins().iter().collect();
    let mut seen = HashSet::new();
    for (id, name) in
        st.apps.iter().filter(|a| useful(a)).map(|a| (&a.id, Cow::Borrowed(a.name.as_str()))).chain(st.pins().iter().filter(|id| st.app(id).is_none()).map(|id| (id, Cow::Owned(st.app_name(id)))))
    {
        if (only && !pins.contains(id)) || b.drawer_hidden.contains(id) || !seen.insert(id) {
            continue;
        }
        let i = rank(st, &names, id, &name);
        rows[i].1.push(id.as_str());
    }
    rows.retain(|r| !r.1.is_empty());
    rows
}
fn columns(width: f32, pixels: i32, setting: usize) -> usize {
    let auto = if pixels.max(width as i32) >= 2560 { 10 } else { 8 };
    (if setting == 0 { auto } else { setting.clamp(6, 12) }).min(((width - 56.) / 58.).max(1.) as usize)
}
fn cols(st: &State, ctx: Ctx) -> usize {
    columns(ctx.w, st.drawer.pixels, st.cfg.bar.drawer_columns)
}
const TILE: f32 = 85.;
const TITLE: f32 = 36.;
const HEADER: f32 = 56.;
const PAD: f32 = 18.;
fn height(rows: &[(String, Vec<&str>)], n: usize) -> f32 {
    rows.iter().map(|r| TITLE + TILE * r.1.len().div_ceil(n) as f32).sum::<f32>().max(110.)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = cols(st, ctx);
    ((n as f32 * 100. + 2. * PAD).min(ctx.w - 16.), height(&list(st, st.drawer.only), n) + HEADER + PAD * 2.)
}
pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEADER).cut_top(34.);
    let count = list(st, true).iter().map(|r| r.1.len()).sum::<usize>();
    for (label, w, on, act) in
        [("刷新".to_string(), 62f32, false, Action::Refresh), ("管理固定".into(), 90., st.drawer.manage, Action::Manage), (format!("仅看已固定 ({count})"), 144., st.drawer.only, Action::Filter)]
    {
        let width = w.min(head.w);
        ui.button(head.cut_right(width).inset(3., 0.), None, &label, if on { Kind::Primary } else { Kind::Normal }, Act::Organize(act));
    }
    if head.w > 72. {
        ui.text("App 抽屉", head.inset(6., 0.), 18., 650, ui.c.text);
    }
    ui.out.body = Some((a, height(&list(st, st.drawer.only), cols(st, ui.ctx))));
}
fn dot(pinned: bool, hover: bool, manage: bool) -> (bool, f32) {
    if pinned {
        (true, 1.)
    } else if hover || manage {
        (false, 0.88)
    } else {
        (false, 0.16)
    }
}
fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let st = ui.st;
    let name = st.cfg.bar.drawer_names.get(id).cloned().unwrap_or_else(|| st.app_name(id));
    let menu = Act::Open(What::Menu(Menu::DrawerTile(id.into())));
    let q = r.inset(2., 2.);
    let sprite = format!("drawer:{id}");
    let spot = ui.spot(q, &name, 12., Act::Launch(id.into()));
    spot.alt = menu.clone();
    spot.pic = Some(sprite.clone());
    let key = st.cfg.bar.icons.get(id).map_or(id, String::as_str);
    use crate::{
        tactile3d::{AppIcon, Content, Tile},
        ui::{Drawn, Sprite},
    };
    let disk = rect(q.cx() - 28., q.y - 1., 56., 56.);
    let icon = AppIcon(ui.p.sees(disk).then(|| st.icon(key)).flatten());
    ui.out.sprites.push(Sprite { key: sprite, r: disk, draw: Drawn::Tactile(Tile(st.material(), Content::App(icon, name.clone(), None))), magnify: false });
    ui.center(&name, rect(q.x + 2., q.y + 54., q.w - 4., 21.), 12., 450, ui.c.text);
    let (pin, opacity) = dot(st.pins().iter().any(|x| x == id), st.drawer.hover.as_deref() == Some(id), st.drawer.manage);
    let hit = rect(q.x, q.y, 18., 18.);
    let circle = hit.center(10., 10.);
    if pin {
        ui.p.fill(circle, 5., rgb(0x22c55e));
    }
    ui.p.stroke(circle, 5., if pin { 0.7 } else { 1.1 }, ui.c.text.alpha(if pin { 0.55 } else { opacity }));
    let label = if pin { "从任务栏取消固定" } else { "固定到任务栏" };
    let spot = ui.spot(hit, label, 9., if pin { Act::Unpin(id.into()) } else { Act::Pin(id.into()) });
    spot.alt = menu;
    spot.tip = Some(label.into());
}
pub fn body(ui: &mut Ui) {
    let mut a = ui.p.area();
    let n = cols(ui.st, ui.ctx);
    let rows = list(ui.st, ui.st.drawer.only);
    if rows.is_empty() {
        ui.center("暂无应用", a, 14., 400, ui.c.dim);
    }
    for (title, apps) in rows {
        let mut head = a.cut_top(TITLE).inset(6., 0.);
        let width = (ui.p.measure(&title, 14., 600) + 12.).min(head.w - 48.);
        ui.text(&title, head.cut_left(width), 14., 600, ui.c.accent);
        ui.text(&apps.len().to_string(), head, 12., 500, ui.c.dim);
        for row in apps.chunks(n) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(n, 0.)) {
                tile(ui, r, id)
            }
        }
    }
}
pub fn edit(ui: &mut Ui, group: bool) {
    let mut a = ui.p.area().inset(20., 18.);
    ui.text(if group { "新建分类并移入" } else { "重命名应用" }, a.cut_top(34.), 16., 600, ui.c.text);
    ui.field(a.cut_top(38.), Field::DrawerName, "输入名称", None, 14.);
    let mut row = a.cut_bottom(34.);
    ui.button(row.cut_right(88.), None, "保存", Kind::Primary, Act::Organize(Action::Save));
    row.cut_right(8.);
    ui.button(row.cut_right(88.), None, "取消", Kind::Normal, Act::Open(What::Drawer));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seven_groups_and_shortcuts() {
        for (i, name) in ["T3 Code", "企业微信", "WPS", "剪映", "CareyClash", "CareyPhoto", "Quartz"].iter().enumerate() {
            assert_eq!(category(name), i)
        }
        for name in ["Uninstall Pro", "卸载", "帮助", "ReadMe.txt", "app Help"] {
            assert!(!useful(&App { name: name.into(), ..Default::default() }))
        }
    }
    #[test]
    fn vertical_grid() {
        assert_eq!(columns(1920., 1920, 0), 8);
        assert_eq!(columns(1706., 2560, 0), 10);
        assert_eq!(columns(1920., 3840, 0), 10);
        assert_eq!(columns(1920., 3840, 9), 9);
        let h = height(&[("a".into(), vec![""; 81]), ("b".into(), vec![""; 2])], 8);
        assert_eq!(h, TITLE * 2. + TILE * 12.);
        let p = crate::layout::anchor_popup_centered(rect(400., 710., 40., 40.), (836., h + HEADER + PAD * 2.), rect(0., 0., 1366., 768.));
        assert!(p.scrollable && h > p.rect.h);
    }
    #[test]
    fn pin_visibility() {
        assert_eq!(dot(true, false, false), (true, 1.));
        assert_eq!(dot(false, true, false), dot(false, false, true));
        assert!(dot(false, false, false).1 < 0.2);
    }
}

#[test]
fn pins_follow_dock() {
    let mut st = crate::render::demo(true, None, None);
    let key = st.tasks[0].id.clone();
    st.drawer.removed.insert(key.clone(), st.tasks[0].windows.clone());
    let mut running = st.tasks.clone();
    running[0].pinned = false;
    reconcile(&mut st.drawer.removed, &mut running);
    assert!(!running.iter().any(|t| t.id == key));
    reconcile(&mut st.drawer.removed, &mut st.tasks);
    assert!(st.drawer.removed.is_empty());
    let id = st.apps[0].id.clone();
    st.cfg.bar.pins = Some(vec![id.clone()]);
    assert_eq!(list(&st, true)[0].1, [id.as_str()]);
    st.cfg.bar.pins = Some(vec![]);
    assert!(list(&st, true).is_empty());
    st.cfg.bar.drawer_groups.insert(id.clone(), "自定义".into());
    assert!(list(&st, false).iter().any(|r| r.0 == "自定义" && r.1 == [id.as_str()]));
    st.cfg.bar.drawer_hidden.push(id);
    assert!(list(&st, false).iter().all(|r| r.0 != "自定义"));
}
