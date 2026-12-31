//! The drawer is a single vertical list. Pins always refer to the dock.
use crate::careydesk::{chat_client, is_electron_wrapper, is_game_like, is_t3_like, ChatClient};
use crate::{state::*, ui::*};
use smooth_core::config::{Bar, Island};
use smooth_core::{color::rgb, rect, Rect};
use smooth_platform::apps::App;
use std::collections::HashSet;
mod catalog;
use catalog::{brand, purpose, wallpaper};
pub use catalog::{dock_locked, running_class, scan, Classes};

#[derive(Default)]
pub struct Drawer {
    /// Removing a running pin hides its current instances until they close or it is pinned again.
    pub installed: Classes,
    pub live: Classes,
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

/// Original v1.01 priority within each slot. Match executable basenames, not their parent folders.
fn automatic(name: &str, id: &str, target: &str) -> (Island, usize) {
    use Island::*;
    let leaf = |s: &str| s.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    let n = name.trim().to_lowercase();
    let i = leaf(id);
    let exe = leaf(target);
    let has = |s: &str| n.contains(s) || i.contains(s) || exe.contains(s);
    let priority = |rules: &[&[&str]]| rules.iter().position(|keys| keys.iter().any(|k| has(k)));
    if is_t3_like(name, id, target) {
        return (DeskAi, 0);
    }
    if let Some(kind) = chat_client(name, id, target) {
        return (DeskChat, if kind == ChatClient::Work { 1 } else { 0 });
    }
    if wallpaper(name, id, target) {
        return (DeskWork, 9);
    }
    if is_game_like(name, id, target) || has("epicgameslauncher") || has("riotclient") || has("leagueclient") {
        let p = priority(&[
            &["steam"],
            &["epic games", "epicgameslauncher"],
            &["wegame"],
            &["英雄联盟", "league of legends", "leagueclient"],
            &["云顶之弈", "teamfight tactics"],
            &["riot client", "riotclient", "拳头客户端"],
        ]);
        return (DeskGames, p.unwrap_or(6));
    }
    if let Some(p) = priority(&[
        &["咕噜咕噜", "gulugulu", "哔哩哔哩", "bilibili"],
        &["优酷", "youku"],
        &["腾讯视频", "qqlive"],
        &["爱奇艺", "iqiyi", "qyclient"],
        &["网易云音乐", "cloudmusic"],
        &["qq音乐", "qq 音乐", "qqmusic"],
        &["酷狗", "kugou"],
        &["汽水音乐", "sodamusic"],
        &["抖音", "douyin", "tiktok"],
        &["potplayer"],
        &["剪映", "capcut", "jianying"],
    ]) {
        return (DeskMedia, p);
    }
    if let Some(p) = priority(&[&["life115", "115生活", "115网盘", "115浏览器", "115chrome", "115pc", "115.exe"], &["百度网盘", "baidunetdisk"], &["google drive", "googledrivefs", "google 云端硬盘"]])
    {
        return (DeskCloud, p);
    }
    if n == "115" || i == "115" {
        return (DeskCloud, 0);
    }
    if let Some((category, _)) = [target, id, name].into_iter().find_map(smooth_core::dedicated::identify) {
        return match category {
            smooth_core::dedicated::Category::Music => (DeskMedia, 11),
            smooth_core::dedicated::Category::Cloud => (DeskCloud, 3),
        };
    }
    if n == "360" || has("360") && (has("chrome") || has("浏览器") || has("360se")) {
        return (DeskWeb, 3);
    }
    if let Some(p) = priority(&[&["microsoft edge", "msedge"], &["chrome", "谷歌浏览器"], &["firefox", "火狐浏览器"]]) {
        return (DeskWeb, p);
    }
    if n == "edge" || i == "edge" || exe == "edge.exe" {
        return (DeskWeb, 0);
    }
    if let Some(p) = priority(&[&["飞书", "feishu", "lark"], &["钉钉", "dingtalk"], &["telegram"]]) {
        return (DeskChat, p + 2);
    }
    if let Some(p) = priority(&[&["gemini"], &["antigravity"], &["chatgpt"], &["claude"], &["codex"], &["kiro"]]) {
        return (DeskAi, p + 1);
    }
    if let Some(p) = priority(&[&["careyclash"], &["careyfiles"], &["careytaskmgr"], &["careyphoto"], &["careydisk"], &["careyclean"], &["argus"], &["arroxy"], &["carey"]]) {
        return (DeskWork, p);
    }
    brand(&[&n, &exe, &i]).or_else(|| purpose(&n)).or_else(|| purpose(&exe)).unwrap_or((Apps, 0))
}

fn installed(st: &State, a: &App) -> (Island, usize) {
    st.drawer.installed.get(&a.id).copied().unwrap_or_else(|| automatic(&a.name, &a.id, &a.target))
}

fn legacy(name: &str, auto: Island) -> Option<Island> {
    use Island::*;
    Some(match name {
        "AI 与智能体" => DeskAi,
        "影音与创作" => DeskMedia,
        "CareyDesk 工具箱" => DeskWork,
        "浏览与沟通" => {
            if auto == DeskChat {
                DeskChat
            } else {
                DeskWeb
            }
        }
        "办公与文档" => Apps,
        "开发与效率" => {
            if matches!(auto, DeskCloud | DeskWork) {
                auto
            } else {
                Apps
            }
        }
        _ => return None,
    })
}

pub fn useful(a: &App) -> bool {
    let name = a.name.to_lowercase();
    let exe = a.target.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    !name.trim().is_empty()
        && !["uninstall", "卸载", "帮助", "readme", "read me", "help", "说明文档", "自述文件"].iter().any(|s| name.contains(s))
        && !exe.starts_with("unins")
        && !is_electron_wrapper(&name, &a.target)
        && !is_electron_wrapper("", &a.id)
}

/// Expose existing free-form drawer groups in Settings without rewriting the saved mappings.
pub fn register_groups(b: &mut Bar) {
    for name in b.drawer_groups.values() {
        if name.trim().is_empty() || legacy(name, Island::Apps).is_some() || b.categories.iter().any(|c| c.name == *name) {
            continue;
        }
        if let Some(slot) = b.next_free_custom_slot() {
            b.categories.push(smooth_core::config::CustomCategory { slot, name: name.clone(), ..Default::default() });
        }
    }
}

pub fn groups(st: &State) -> Vec<String> {
    let b = &st.cfg.bar;
    let mut names: Vec<_> = b.categories.iter().filter(|c| c.enabled).map(|c| c.name.clone()).collect();
    for s in b.drawer_groups.values() {
        if !s.trim().is_empty() && legacy(s, Island::Apps).is_none() && !b.categories.iter().any(|c| c.name == *s) && !names.contains(s) {
            names.push(s.clone())
        }
    }
    names
}

pub fn identity(st: &State, id: &str) -> Option<(Island, usize)> {
    let name = st.app_name(id);
    let target = st
        .wins
        .iter()
        .find(|w| st.owner.get(&w.hwnd).is_some_and(|owner| owner == id))
        .map(|w| w.exe.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| st.app(id).map(|a| a.target.as_str()))
        .unwrap_or(id);
    (!is_electron_wrapper(&name, target) && !is_electron_wrapper("", id)).then(|| {
        st.drawer.installed.get(id).or_else(|| st.drawer.live.get(target)).copied().unwrap_or_else(|| {
            let known = automatic(&name, id, target);
            if known.0 != Island::Apps { return known }
            purpose(target).unwrap_or(known)
        })
    })
}

type Key = (usize, usize, usize);
pub fn placement(st: &State, names: &[String], id: &str, (auto, priority): (Island, usize)) -> Option<Key> {
    let b = &st.cfg.bar;
    // A T3 shortcut and its live window share manual category and drag preferences.
    let matches = |x: &String| x == id || (auto, priority) == (Island::DeskAi, 0) && identity(st, x) == Some((auto, priority));
    let index = |name: &str| names.iter().position(|n| n == name);
    let slot = |s| b.categories.iter().find(|c| c.slot == s);
    let assigned = b.categories.iter().find(|c| c.customized && c.apps.iter().any(matches));
    let rank = if let Some(name) = b.drawer_groups.get(id).or_else(|| b.drawer_groups.iter().find(|(k, _)| matches(k)).map(|(_, v)| v)).filter(|s| !s.trim().is_empty()) {
        index(name).or_else(|| index(&slot(legacy(name, auto)?)?.name))?
    } else {
        let c = assigned.or_else(|| slot(auto).filter(|c| !c.customized)).or_else(|| slot(Island::Apps))?;
        index(&c.name)?
    };
    let manual = b.app_order.iter().position(matches).or_else(|| assigned.filter(|c| c.name == names[rank]).and_then(|c| c.apps.iter().position(matches)));
    Some((rank, manual.unwrap_or(usize::MAX), priority))
}
pub fn key(st: &State, names: &[String], id: &str) -> Option<Key> {
    placement(st, names, id, identity(st, id)?)
}
pub fn group(st: &State, names: &[String], id: &str) -> usize {
    key(st, names, id).map_or(usize::MAX, |k| k.0)
}

/// While following Windows pins, supply the original v1.01 launchers even when idle.
/// This is local to CareyDesk. An explicit pin list always replaces these defaults.
pub fn default_pins(st: &State) -> Vec<String> {
    let apps: Vec<_> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let ids: Vec<_> = st.shortcuts.iter().map(|s| s.id.clone()).collect();
    let mut pins = smooth_core::tasks::mend(&ids, &st.shortcuts, &apps);
    use Island::*;
    // A T3 launcher with arguments can identify itself as the script host.
    // Keep the actionable shortcut, never a bare host executable.
    for id in &mut pins {
        if let Some(link) = st.shortcuts.iter().find(|s| s.id == *id && s.program.is_empty() && is_t3_like(&smooth_platform::util::file_stem(&s.file), &s.file, "")) {
            *id = link.file.clone();
        }
    }
    pins.retain(|id| !dock_locked(st, id));
    let mut seen: HashSet<_> = pins.iter().filter_map(|id| identity(st, id)).collect();
    for a in st.apps.iter().filter(|a| useful(a)) {
        let pair = installed(st, a);
        let default = matches!(pair, (DeskGames, 0..=6) | (DeskWeb, 0..=3) | (DeskMedia, 0..=3) | (DeskChat, 0..=1) | (DeskAi, 1..=3));
        if default && !dock_locked(st, &a.id) && (seen.insert(pair) || pair == (DeskGames, 6)) && !pins.contains(&a.id) {
            pins.push(a.id.clone());
        }
    }
    pins
}

pub fn reconcile(removed: &mut std::collections::HashMap<String, Vec<isize>>, tasks: &mut Vec<smooth_core::tasks::Task>) {
    removed.retain(|key, handles| tasks.iter().any(|t| !t.pinned && t.id == *key && t.windows.iter().any(|h| handles.contains(h))));
    tasks.retain(|t| !removed.contains_key(&t.id));
}
fn list(st: &State, only: bool) -> Vec<(String, Vec<&str>)> {
    catalogue(st, only, false)
}

fn catalogue(st: &State, only: bool, settings: bool) -> Vec<(String, Vec<&str>)> {
    let b = &st.cfg.bar;
    let names = groups(st);
    let mut rows: Vec<_> = names.iter().cloned().map(|s| (s, vec![])).collect();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut t3 = false;
    let mut add = |id, auto| {
        if !seen.insert(id) || (!settings && b.drawer_hidden.iter().any(|x| x == id)) {
            return;
        }
        let Some(auto) = auto else { return };
        if auto == (Island::DeskAi, 0) && std::mem::replace(&mut t3, true) {
            return;
        }
        if let Some(k) = placement(st, &names, id, auto) {
            entries.push((k, id));
        }
    };
    for id in st.pins() {
        add(id.as_str(), identity(st, id));
    }
    if !only {
        for a in st.apps.iter().filter(|a| useful(a)) {
            add(a.id.as_str(), Some(installed(st, a)));
        }
    }
    if settings {
        for id in st.tasks.iter().map(|t| &t.id).chain(b.categories.iter().flat_map(|c| &c.apps)) {
            add(id.as_str(), identity(st, id));
        }
    }
    entries.sort_by_key(|r| r.0);
    for ((i, _, _), id) in entries {
        rows[i].1.push(id);
    }
    rows.retain(|r| !r.1.is_empty());
    rows
}

pub fn settings_groups(st: &State) -> Vec<Vec<String>> {
    let rows = catalogue(st, false, true);
    st.cfg
        .bar
        .categories
        .iter()
        .map(|cat| {
            if !cat.enabled {
                return cat.apps.clone();
            }
            rows.iter().find(|r| r.0 == cat.name).map(|r| r.1.iter().map(|id| id.to_string()).collect()).unwrap_or_default()
        })
        .collect()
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
    ui.icon_button(head.cut_right(32.).center(30., 30.), g::CLOSE, "关闭", Act::Close);
    head.cut_right(4.);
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
    let key = st.icon_key(id);
    use crate::{
        tactile3d::{AppIcon, Content, Tile},
        ui::{Drawn, Sprite},
    };
    let disk = rect(q.cx() - 28., q.y - 1., 56., 56.);
    let icon = AppIcon(ui.p.sees(disk).then(|| st.icon(key)).flatten());
    ui.out.sprites.push(Sprite { key: sprite, r: disk, draw: Drawn::Tactile(Tile(st.material(), Content::App(icon, name.clone(), None))), magnify: false });
    ui.center(&name, rect(q.x + 2., q.y + 54., q.w - 4., 21.), 12., 450, ui.c.text);
    if dock_locked(st, id) { return; }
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
    let mut head = a.cut_top(34.);
    ui.icon_button(head.cut_right(30.).center(28., 28.), g::CLOSE, "关闭", Act::Close);
    ui.text(if group { "新建分类并移入" } else { "重命名应用" }, head, 16., 600, ui.c.text);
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
    fn default_groups_and_shortcuts() {
        assert_eq!(groups(&crate::render::demo(true, None, None)), ["游戏", "视频与音乐", "浏览器", "网盘", "聊天", "AI 软件", "Carey 与工具", "其他应用"]);
        for name in ["Uninstall Pro", "卸载", "帮助", "ReadMe.txt", "app Help"] {
            assert!(!useful(&App { name: name.into(), ..Default::default() }))
        }
    }
    #[test]
    fn v101_priorities_and_executables() {
        use Island::*;
        for (slot, names) in [
            (DeskGames, &["Steam", "Epic Games", "WeGame", "英雄联盟", "云顶之弈", "Riot Client", "原神"][..]),
            (DeskMedia, &["Bilibili", "Youku", "QQLive", "iQIYI", "网易云音乐", "QQ 音乐", "酷狗", "SodaMusic", "TikTok", "PotPlayer", "CapCut"]),
            (DeskWeb, &["Edge", "Chrome", "Firefox", "360 极速浏览器X"]),
            (DeskCloud, &["115浏览器", "百度网盘", "Google Drive"]),
            (DeskChat, &["微信", "企业微信", "飞书", "钉钉", "Telegram"]),
            (DeskAi, &["T3", "Gemini", "Antigravity", "ChatGPT", "Claude", "Codex", "Kiro"]),
            (DeskWork, &["CareyClash", "CareyFiles", "CareyTaskMgr", "CareyPhoto", "CareyDisk", "CareyClean", "Argus", "Arroxy"]),
        ] {
            for (idx, name) in names.iter().enumerate() {
                assert_eq!(automatic(name, "", ""), (slot, idx), "{name}");
            }
        }
        for (exe, slot, idx) in [
            ("115chrome.exe", DeskCloud, 0),
            ("BaiduNetdisk.exe", DeskCloud, 1),
            ("GoogleDriveFS.exe", DeskCloud, 2),
            ("360ChromeX.exe", DeskWeb, 3),
            ("WXWork.exe", DeskChat, 1),
            ("Weixin.exe", DeskChat, 0),
            ("WeChat.exe", DeskChat, 0),
            ("T3 Code (Beta).exe", DeskAi, 0),
            ("leagueclient.exe", DeskGames, 3),
        ] {
            assert_eq!(automatic("app", "", exe), (slot, idx), "{exe}");
        }
        assert_eq!(automatic("微信", "", r"C:\Weixin\WeChatAppEx.exe").0, Apps);
        assert_eq!(automatic("微信开发者工具", "", "").0, Apps);
        assert_eq!(automatic("卸载微信", "", "Weixin.exe").0, Apps);
    }

    #[test]
    fn mixed_pins_and_live_tasks_share_order_and_overrides() {
        use crate::views::bar::tasks;
        use smooth_core::tasks::Task;
        let mut st = crate::render::demo(true, None, None);
        let ids = ["WPS", "ChatGPT", "企业微信", "Antigravity", "Gemini", "T3 Code", "微信", "T3", "Electron"];
        st.tasks = ids.into_iter().map(|id| Task { id: id.into(), pinned: id != "T3", windows: if id == "T3" { vec![1234] } else { vec![] } }).collect();
        st.cfg.bar.pins = Some(ids.into_iter().filter(|s| *s != "T3").map(String::from).collect());
        let order = |s: &State| tasks(s, 1).into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(order(&st), ["微信", "企业微信", "T3", "Gemini", "Antigravity", "ChatGPT", "WPS"]);
        assert!(!tasks(&st, 1)[2].pinned);
        assert_eq!(list(&st, true)[1].1, ["T3 Code", "Gemini", "Antigravity", "ChatGPT"]);
        st.cfg.bar.drawer_groups.insert("微信".into(), "浏览与沟通".into());
        st.cfg.bar.drawer_groups.insert("Gemini".into(), "AI 与智能体".into());
        st.cfg.bar.drawer_groups.insert("WPS".into(), "游戏".into());
        st.cfg.bar.app_order = vec!["ChatGPT".into(), "T3".into(), "Gemini".into(), "Antigravity".into()];
        st.cfg.repair();
        assert_eq!(order(&st), ["WPS", "微信", "企业微信", "ChatGPT", "T3", "Gemini", "Antigravity"]);
        assert_eq!(list(&st, true)[2].1, ["ChatGPT", "T3 Code", "Gemini", "Antigravity"]);
        st.cfg.bar.categories[2].customized = true;
        st.cfg.bar.categories[2].apps = vec!["企业微信".into()];
        assert_eq!(order(&st)[1], "企业微信");
        st.cfg.bar.drawer_groups.insert("企业微信".into(), "其他应用".into());
        assert_eq!(order(&st).last().unwrap(), "企业微信");
    }

    #[test]
    fn dedicated_apps_stay_in_drawer_but_never_in_windows_pins_or_live_buttons() {
        use smooth_core::tasks::{Shortcut, Task};
        let mut st = crate::render::demo(true, None, None);
        st.apps = vec![App { id: "opaque".into(), name: "Player".into(), target: r"X:\Apps\CloudMusic.exe".into(), ..Default::default() }];
        st.shortcuts = ["opaque", "com.soda.music", "115.Life115.Desktop", "BaiduNetdisk.exe", "GoogleDriveFS.exe", "PotPlayer", "Steam"].map(|id| Shortcut { id: id.into(), file: id.into(), ..Default::default() }).to_vec();
        st.taskbar_pins = default_pins(&st);
        assert_eq!(st.pins(), ["PotPlayer", "Steam"]);
        assert!(list(&st, false).iter().any(|r| r.1.contains(&"opaque")));
        st.tasks = ["opaque", "PotPlayer"].map(|id| Task { id: id.into(), pinned: true, ..Default::default() }).to_vec();
        for (hwnd, exe, minimized) in [(901, "qishui.exe", false), (902, "Spotify.exe", true), (903, "vlc.exe", false), (904, "Life115.exe", true), (905, "BaiduNetdisk.exe", false), (906, "GoogleDriveFS.exe", true)] {
            let id = format!("running-{hwnd}");
            st.owner.insert(hwnd, id.clone());
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Spotify".into(), aumid: String::new(), exe: exe.into(), pid: 900, minimized, monitor: 1 });
            st.tasks.push(Task { id, pinned: false, windows: vec![hwnd] });
        }
        for grouped in [true, false] {
            st.cfg.bar.group_apps = grouped;
            let ids: Vec<_> = crate::views::bar::tasks(&st, 1).into_iter().map(|t| t.id).collect();
            assert_eq!(ids, ["PotPlayer", "running-903"]);
        }
    }

    #[test]
    fn electron_shortcut_and_window_never_replace_the_running_t3() {
        use smooth_core::tasks::Task;
        let mut st = crate::render::demo(true, None, None);
        st.apps = [
            ("wrapper", "T3 Code", r"X:\tool\electron\dist\electron.exe"),
            ("launcher", "T3 Code", "T3 Code.exe"),
            ("com.t3tools.t3code", "T3 Code (Beta)", "T3 Code (Beta).exe"),
            ("Gemini", "Gemini", "Gemini.exe"),
        ]
        .into_iter()
        .map(|(id, name, target)| App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() })
        .collect();
        st.cfg.bar.pins = Some(vec!["wrapper".into(), "launcher".into(), "Gemini".into()]);
        st.tasks = st.pins().iter().map(|id| Task { id: id.clone(), pinned: true, ..Default::default() }).collect();
        for (hwnd, id) in [(901, "electron.exe"), (902, "com.t3tools.t3code")] {
            st.tasks.push(Task { id: id.into(), pinned: false, windows: vec![hwnd] });
        }
        st.cfg.bar.drawer_groups.insert("wrapper".into(), "AI 软件".into());
        let tasks = crate::views::bar::tasks(&st, 1);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].id, "com.t3tools.t3code");
        assert_eq!(tasks[0].windows, [902]);
        assert_eq!(tasks[1].id, "Gemini");
        assert_eq!(list(&st, false), [("AI 软件".into(), vec!["launcher", "Gemini"])]);
        assert!(!is_t3_like("T3", "com.t3tools.t3code", "path/to/Electron.exe"));
    }

    #[test]
    fn migrate_six_slots_without_overwriting_customizations() {
        let mut st = crate::render::demo(true, None, None);
        st.cfg.bar.categories.truncate(6);
        st.cfg.bar.categories.swap(0, 1);
        st.cfg.bar.categories[0].name = "影音".into();
        st.cfg.bar.drawer_groups.insert("WPS".into(), "工作".into());
        st.cfg.bar.drawer_groups.insert("Chrome".into(), "影音与创作".into());
        st.cfg.repair();
        register_groups(&mut st.cfg.bar);
        let names = groups(&st);
        assert_eq!(names, ["影音", "游戏", "浏览器", "网盘", "聊天", "AI 软件", "Carey 与工具", "其他应用", "工作"]);
        assert_eq!(group(&st, &names, "Chrome"), 0);
        assert_eq!(group(&st, &names, "WPS"), 8);
        st.cfg.repair();
        register_groups(&mut st.cfg.bar);
        assert_eq!(groups(&st), names);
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
