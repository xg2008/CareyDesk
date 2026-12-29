//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::Fence(index) => {
            use crate::fences::{change, remove};
            let n = *index;
            let Some(z) = st.cfg.fences.zones.get(n) else { return vec![] };
            let mut items = vec![
                i(g::ADD, "新增分区", Act::AddFence),
                i(g::EDIT, "重命名", Act::Open(What::RenameFence(n))),
                i(g::LOCK, if z.locked { "解锁位置" } else { "锁定位置" }, change(n, |z| z.locked ^= true)),
                i(g::FOLDER, "绑定目录…", Act::Browse(crate::pick::Purpose::Fence(z.id.clone()))),
            ];
            if let Some(path) = &z.folder_path {
                items.push(i(g::RIGHT, "打开目录", Act::Url(path.clone())));
                items.push(i(g::UNPIN, "改为虚拟分区", change(n, |z| z.folder_path = None)));
            }
            items.push(None);
            items.push(bad(g::DELETE, "删除分区，保留文件", remove(n)));
            items
        }
        Menu::DesktopWidget(kind) => {
            use super::desktop_widgets::change;
            use smooth_core::config::WidgetSize::*;
            let mut items = Vec::new();
            for (s, label) in [(Small, "小尺寸"), (Medium, "中尺寸"), (Large, "大尺寸")] {
                let on = st.cfg.widgets.items.iter().any(|w| w.kind == *kind && w.size == s);
                items.push(i(if on { g::CHECK } else { g::WINDOW }, label, change(*kind, move |w| w.size = s)));
            }
            items.extend([
                None,
                i(g::LOCK, if st.cfg.widgets.locked { "解锁位置" } else { "锁定位置" }, Act::Set(std::rc::Rc::new(|c| c.widgets.locked ^= true))),
                i(g::HIDE, "隐藏此小组件", change(*kind, |w| w.enabled = false)),
                i(g::SETTINGS, "小组件设置", Act::Open(What::Settings(Page::Widgets))),
            ]);
            items
        }
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            if crate::careydesk::is_ai_app_id(st, id) {
                v.insert(0, i(g::FOLDER, "项目与对话", Act::Toggle(What::Widget(smooth_core::config::Island::DeskFolders))));
            }
            v.push(bad(g::STOP, "完全退出", Act::EndTask(id.clone())));
            v
        }
        Menu::Clash => vec![
            bad(g::STOP, "完全退出", Act::EndTask(crate::careydesk::ICON_CLASH.into())),
        ],
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(bad(g::STOP, "完全退出", Act::EndTask(id.clone())));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None];
            }
            let search = if st.cfg.search.double_ctrl_enabled { "全局搜索    双击 Ctrl" } else { "全局搜索" };
            v.extend([
                i(g::SEARCH, search, Act::Open(What::Start)),
                i(g::HEADPHONES, "黑胶歌词播放器", Act::Open(What::Player { fullscreen: false })),
                None,
                i(QUESTION, "实用工具箱", Act::None),
                i(g::FOLDER, "文件管理器", Act::Files),
            ]);
            for (glyph, name, act) in super::home::shortcuts(st) {
                let label = match act {
                    Act::Set(_) => if st.cfg.fences.enabled { "关闭桌面分区" } else { "开启桌面分区" },
                    Act::Open(What::Settings(_)) => {
                        v.push(None);
                        name
                    }
                    _ => name,
                };
                v.push(i(glyph, label, act));
            }
            v.extend([
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                i(g::CLOSE, tr("Quit"), Act::Quit),
                None,
                bad(g::DELETE, "一键卸载并还原", Act::Open(What::ConfirmUninstall)),
            ]);
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::ExplorerRecent => {
            let mut v = vec![
                i(g::FOLDER, tr("Open CareyFiles"), Act::Files),
                i(g::WINDOW, "用系统资源管理器打开", Act::Url("explorer.exe".into())),
                bad(g::STOP, "完全退出", Act::EndTask(smooth_core::tasks::EXPLORER.into())),
                None,
                i(QUESTION, tr("Recent folders"), Act::None),
            ];
            let recent = crate::careydesk::recent_folders();
            for (name, path) in recent {
                v.push(i(g::FOLDER, &name, Act::Url(path)));
            }
            if !st.ai_folders.is_empty() {
                v.push(None);
                for f in st.ai_folders.iter().take(4) {
                    v.push(i(g::FOLDER, &format!("[{}] {}", f.drive, f.name), Act::Url(f.path.clone())));
                }
            }
            v
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(index) = st.tray.iter().position(|t| t.pin_key == *key && Some(smooth_platform::tray::owner_pid(t)) == *pid) {
                rows.insert(0, i(g::WINDOW, "应用原菜单", Act::TrayMenu(index)));
            }
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, "完全退出", Act::EndProcess(*pid, key.clone())));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
