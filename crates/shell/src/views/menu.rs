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
    disabled: bool,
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
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, disabled: false });
    let dis = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false, disabled: true });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true, disabled: false });
    match m {
        Menu::Group(id) | Menu::AppGroup(id) => {
            let mut v = vec![i(g::ADD, "新建分类并移入", Act::Open(What::DrawerEdit(id.clone(), true)))];
            let names = crate::drawer::groups(st);
            let current = crate::drawer::group(st, &names, id);
            for (index, name) in names.into_iter().enumerate() {
                v.push(i(if index == current { g::CHECK } else { g::APPS }, &name, Act::Organize(crate::drawer::Action::Move(id.clone(), name.clone()))));
            }
            v
        }
        Menu::Layout | Menu::Bind(_) | Menu::Plans => crate::arrange::menu(st, m).into_iter().map(|(glyph, label, act)| i(glyph, &label, act)).collect(),
        Menu::Transfer(n, path) => vec![i(g::FOLDER, "转移到其他分区", Act::Open(What::Project(crate::project::Panel::Targets(*n, path.clone()))))],
        Menu::Fence(index) => {
            use crate::fences::change;
            use smooth_core::config::FenceStackSide;
            let n = *index;
            let Some(z) = st.cfg.fences.zones.get(n) else { return vec![] };
            let active_stack = st.cfg.fences.monitor_stacks.values().find(|s| s.active && s.order.iter().any(|id| id == &z.id));
            let any_expanded = st.cfg.fences.zones.iter().any(|zone| !zone.collapsed);
            let any_collapsed = st.cfg.fences.zones.iter().any(|zone| zone.collapsed);
            let can_stow_all = any_expanded || active_stack.is_none();
            let can_expand_all = any_collapsed || active_stack.is_some();
            let mut rows = vec![
                // 第一组：视图与收纳
                i(if z.collapsed { g::DOWN } else { g::UP }, if z.collapsed { "展开此收纳区" } else { "收纳此区域" }, Act::FenceStow(n)),
                if can_stow_all { i(g::UP, "整体收纳", Act::FenceStowAll(true)) } else { dis(g::UP, "整体收纳") },
                if can_expand_all { i(g::DOWN, "全部展开", Act::FenceStowAll(false)) } else { dis(g::DOWN, "全部展开") },
            ];
            if let Some(stack) = active_stack {
                rows.push(match stack.side {
                    FenceStackSide::Left => i(g::RIGHT, "停靠到右侧", Act::FenceStackSide(n, FenceStackSide::Right)),
                    FenceStackSide::Right => i(g::LEFT, "停靠到左侧", Act::FenceStackSide(n, FenceStackSide::Left)),
                });
            }
            rows.extend([
                None,
                // 第二组：智能整理与兜底
                i(g::BRUSH, "一键整理收纳区", Act::FenceOrganize),
                if st.fence_undo_available { i(g::BACK, "撤销上次整理", Act::FenceUndoOrganize) } else { dis(g::BACK, "撤销上次整理") },
                None,
                // 第三组：快捷管理
                i(g::EDIT, "重命名主题", Act::Open(What::RenameFence(n))),
                i(g::APPS, "排序方式 ▸", Act::Open(What::Menu(Menu::FenceSort(n)))),
                i(if z.locked { g::LOCK } else { g::PIN }, if z.locked { "解锁位置" } else { "锁定位置" }, change(n, |z| z.locked ^= true)),
                i(g::FOLDER, "在文件管理器中打开", Act::FenceOpenFolder(n)),
                i(g::ADD, "新建收纳区", Act::AddFence),
            ]);
            rows
        }
        Menu::FenceSort(index) => {
            use smooth_core::config::FenceSort::*;
            let n = *index;
            let Some(z) = st.cfg.fences.zones.get(n) else { return vec![] };
            [(Name, "按名称"), (Modified, "按修改时间"), (Kind, "按类型")]
                .into_iter()
                .map(|(mode, label)| i(if z.sort == mode { g::CHECK } else { g::APPS }, label, Act::FenceSort(n, mode)))
                .collect()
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
            if !crate::drawer::dock_locked(st, id) {
                v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            }
            v.push(i(g::APPS, "调整分类 ▸", Act::Open(What::Menu(Menu::AppGroup(id.clone())))));
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            let key = id.clone();
            v.push(i(
                if st.cfg.bar.muted_badge_apps.contains(id) { g::BELL } else { g::CHECK },
                "显示此应用未读角标",
                Act::Set(std::rc::Rc::new(move |c| crate::badges::toggle(&mut c.bar.muted_badge_apps, &key))),
            ));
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
        Menu::Clash => vec![i(g::WINDOW, "打开/收起 CareyClash", Act::CareyClash), bad(g::STOP, "完全退出 CareyClash", Act::EndTask(crate::careydesk::ICON_CLASH.into()))],
        Menu::DrawerTile(id) => {
            let key = id.clone();
            vec![
                i(g::WINDOW, "打开", Act::Launch(id.clone())),
                i(g::APPS, "移到其他分类", Act::Open(What::Menu(Menu::Group(id.clone())))),
                i(g::ADD, "新建分类", Act::Open(What::DrawerEdit(id.clone(), true))),
                i(g::EDIT, "重命名", Act::Open(What::DrawerEdit(id.clone(), false))),
                i(g::HIDE, "隐藏", Act::Set(std::rc::Rc::new(move |c| c.bar.drawer_hidden.push(key.clone())))),
            ]
        }
        Menu::DrawerApp(id) => {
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
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false, disabled: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Material => {
            use smooth_core::config::{MaterialMode::*, MaterialTheme::*};
            [("跟随系统", FollowSystem), ("哑光黑曜石", Manual(MatteObsidian)), ("陶瓷白", Manual(PorcelainWhite)), ("半透明烟熏", Manual(TranslucentFrost))]
                .into_iter()
                .map(|(label, mode)| i(if st.cfg.bar.material_mode == mode { g::CHECK } else { g::BRUSH }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.material_mode = mode))))
                .collect()
        }
        Menu::Players | Menu::Cloud | Menu::InstallCatalogApp(_) => vec![],
        Menu::Music | Menu::Bar => vec![
            i(g::BRUSH, "外观材质 ▸", Act::Open(What::Menu(Menu::Material))),
            i(g::HEADPHONES, "选择默认音乐播放器", Act::Open(What::Menu(Menu::Players))),
            i(g::SETTINGS, "CareyDesk 设置", Act::Open(What::Settings(Page::General))),
            i(g::WINDOW, "System 设置", Act::Url("ms-settings:".into())),
            None,
            i(g::RESTART, "重启 CareyDesk", Act::RestartDesk),
            bad(g::DELETE, "一键卸载并还原", Act::Open(What::ConfirmUninstall)),
            bad(g::POWER, "完全退出", Act::Quit),
        ],
        Menu::Files => {
            let mut rows = vec![
                i(g::FOLDER, "打开 CareyFiles", Act::Files),
                i(g::WINDOW, "打开系统资源管理器", Act::Url("explorer.exe".into())),
                i(g::DISK, "磁盘分析（CareyDisk）", Act::DiskAnalyzer),
                i(g::BRUSH, "磁盘维护（CareyClean）", Act::DiskCleaner),
            ];
            if crate::dock::has_folders(st) {
                rows.push(bad(g::CLOSE, "关闭全部文件夹窗口", Act::CloseApp(crate::dock::FOLDERS.into())));
            }
            rows
        }
        Menu::Bin => {
            vec![i(g::FOLDER, "打开回收站", Act::Url("shell:RecycleBinFolder".into())), bad(g::DELETE, "清空回收站…", Act::EmptyBin), i(g::BRUSH, "打开磁盘维护（CareyClean）", Act::DiskCleaner)]
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![];
            if !smooth_core::dedicated::managed_tray(key) {
                rows.push(i(glyph, label, super::quick::toggle_pin(key.clone())));
            }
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
    if let Some(size) = crate::app_picker::size(st, m) {
        return size;
    }
    let v = items(st, ctx.monitor, m);
    if matches!(m, Menu::Bind(_)) {
        return (386., v.len() as f32 * ROW + 14.);
    }
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    if crate::app_picker::draw(ui, m) {
        return;
    }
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
        let mut q = r.inset(11.0, 0.0);
        if i.disabled {
            let faint = c.dim.alpha(c.dim.a * 0.48);
            ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, faint);
            q.cut_left(12.0);
            ui.text(&i.label, q, 13.0, 400, faint);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[test]
fn file_slot_owns_running_and_pinned_windows() {
    use crate::dock::*;
    let mut st = crate::render::demo(false, None, None);
    st.wins.clear();
    st.owner.clear();
    assert!(!has_folders(&st));
    assert_eq!(items(&st, 1, &Menu::Files).len(), 4);
    for h in [101, 102] {
        st.wins.push(smooth_platform::wins::Win { hwnd: h, monitor: 1, title: "folder".into(), exe: "explorer.exe".into(), aumid: String::new(), pid: 0, minimized: false });
        st.owner.insert(h, FOLDERS.into());
    }
    st.tasks = [FOLDERS, "explorer.exe", "CareyFiles.exe", "Microsoft.Windows.Explorer"].map(|id| smooth_core::tasks::Task { id: id.into(), windows: vec![101], pinned: true }).to_vec();
    assert!(super::bar::tasks(&st, 1).is_empty());
    assert!(has_folders(&st));
    assert_eq!(st.windows_on(FOLDERS, 1).len(), 2);
    assert_eq!(super::dock_tip::application(&st, FOLDERS).lines().count(), 3);
    assert!(matches!(&items(&st,1,&Menu::Files)[4].as_ref().unwrap().act,Act::CloseApp(id) if id==FOLDERS));
}

#[test]
fn dedicated_menus_allow_launch_but_never_offer_pin_actions() {
    let mut st = crate::render::demo(true, None, None);
    for id in ["com.soda.music", "网易云音乐", "Apple Music", "Spotify", "115生活", "百度网盘", "Google Drive"] {
        st.cfg.bar.pins = Some(vec![id.into()]);
        for menu in [Menu::DrawerTile(id.into()), Menu::DrawerApp(id.into()), Menu::App(id.into())] {
            let rows = items(&st, 1, &menu);
            assert!(rows.iter().flatten().any(|i| matches!(&i.act, Act::Launch(key) if key == id)));
            assert!(!rows.iter().flatten().any(|i| matches!(i.act, Act::Pin(_) | Act::Unpin(_))));
        }
    }
}

#[test]
fn clash_menu_toggles_or_exits_only_the_desktop_app() {
    let st = crate::render::demo(true, None, None);
    let menu = items(&st, 1, &Menu::Clash);
    let actions = menu.iter().flatten().map(|item| &item.act).collect::<Vec<_>>();
    assert!(matches!(actions.as_slice(), [Act::CareyClash, Act::EndTask(id)] if id == crate::careydesk::ICON_CLASH));
}

#[test]
fn app_submenu_uses_saved_drawer_group() {
    let mut st = crate::render::demo(true, None, None);
    let id = "MSEdge".to_owned();
    let menu = items(&st, 1, &Menu::App(id.clone()));
    let Some(Act::Open(What::Menu(group))) = menu.iter().flatten().find(|i| i.label == "调整分类 ▸").map(|i| &i.act) else { panic!() };
    let checked = |st: &State| items(st, 1, group).into_iter().flatten().filter(|i| i.glyph == g::CHECK).map(|i| i.label).collect::<Vec<_>>();
    assert_eq!(checked(&st), ["浏览器"]);
    let row = items(&st, 1, group).into_iter().flatten().find(|i| i.label == "视频与音乐").unwrap();
    let Act::Organize(crate::drawer::Action::Move(key, name)) = row.act else { panic!() };
    st.cfg.bar.drawer_groups.insert(key, name);
    let path = std::env::temp_dir().join(format!("careydesk-group-{}.toml", std::process::id()));
    st.cfg.save(&path).unwrap();
    st.cfg = smooth_core::config::Config::load(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(checked(&st), ["视频与音乐"]);
}

#[test]
fn material_menu_applies_and_marks_one_choice() {
    use smooth_core::config::MaterialTheme::*;
    let mut st = crate::render::demo(true, None, None);
    let main = items(&st, 1, &Menu::Bar);
    assert!(main.iter().flatten().any(|i| matches!(i.act, Act::Open(What::Menu(Menu::Material)))));
    let options = items(&st, 1, &Menu::Material);
    assert_eq!(options.len(), 4);
    st.cfg.bar.prefer_frost = true;
    for (item, expected) in options.into_iter().flatten().zip([TranslucentFrost, MatteObsidian, PorcelainWhite, TranslucentFrost]) {
        let Act::Set(set) = item.act else { panic!() };
        set(&mut st.cfg);
        assert_eq!(st.material(), expected);
        let checked = items(&st, 1, &Menu::Material).into_iter().flatten().filter(|i| i.glyph == g::CHECK).map(|i| i.label).collect::<Vec<_>>();
        assert_eq!(checked, [item.label]);
    }
}

#[test]
fn fence_context_menu_has_three_groups_states_and_clamps_in_work_area() {
    use smooth_core::config::FenceSort;
    let mut st = crate::render::demo(true, None, None);
    let mut z0 = crate::fences::new_zone("自研产品");
    z0.collapsed = false;
    z0.locked = false;
    let mut z1 = crate::fences::new_zone("IP 影视");
    z1.collapsed = true;
    z1.locked = true;
    z1.sort = FenceSort::Modified;
    st.cfg.fences.zones = vec![z0, z1];
    st.fence_undo_available = false;

    // On expanded zone with one stowed sibling and no undo snapshot:
    let rows = items(&st, 1, &Menu::Fence(0));
    let separators = rows.iter().filter(|r| r.is_none()).count();
    assert_eq!(separators, 2);
    let labels: Vec<_> = rows.iter().flatten().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["收纳此区域", "整体收纳", "全部展开", "一键整理收纳区", "撤销上次整理", "重命名主题", "排序方式 ▸", "锁定位置", "在文件管理器中打开", "新建收纳区"]
    );
    let undo_item = rows.iter().flatten().find(|r| r.label == "撤销上次整理").unwrap();
    assert!(undo_item.disabled);

    // On minimized bar with undo snapshot available:
    st.fence_undo_available = true;
    let bar_rows = items(&st, 1, &Menu::Fence(1));
    assert_eq!(bar_rows[0].as_ref().unwrap().label, "展开此收纳区");
    assert!(!bar_rows.iter().flatten().find(|r| r.label == "撤销上次整理").unwrap().disabled);
    assert!(bar_rows.iter().flatten().any(|r| r.label == "解锁位置"));

    // Sort submenu highlights current sort mode.
    let sort_rows = items(&st, 1, &Menu::FenceSort(1));
    let checked: Vec<_> = sort_rows.iter().flatten().filter(|r| r.glyph == g::CHECK).map(|r| r.label.as_str()).collect();
    assert_eq!(checked, ["按修改时间"]);

    // Work area clamping keeps full 3-group menu strictly inside display bounds from all corners.
    let sh = smooth_compose::Gfx::fonts().unwrap();
    let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
    let menu_size = size(&st, &sh, ctx, &Menu::Fence(1));
    let work = rect(0.0, 0.0, 1920.0, 1040.0);
    for (x, y) in [(0.0, 0.0), (1915.0, 10.0), (10.0, 1035.0), (1915.0, 1035.0), (960.0, 520.0)] {
        let r = crate::layout::within(crate::layout::at(&st, ctx, x, y, menu_size), work);
        assert!(r.x >= work.x && r.y >= work.y && r.right() <= work.right() + 0.01 && r.bottom() <= work.bottom() + 0.01, "menu clipped at ({x},{y}): {r:?}");
    }

    // In active stack mode, context menu offers Left/Right dock-side switching.
    let id0 = st.cfg.fences.zones[0].id.clone();
    let id1 = st.cfg.fences.zones[1].id.clone();
    st.cfg.fences.monitor_stacks.insert(
        "primary".into(),
        smooth_core::config::FenceMonitorStack { active: true, side: smooth_core::config::FenceStackSide::Left, expanded_id: None, order: vec![id0, id1] },
    );
    let left_rows = items(&st, 1, &Menu::Fence(0));
    assert!(left_rows.iter().flatten().any(|r| r.label == "停靠到右侧" && matches!(r.act, Act::FenceStackSide(0, smooth_core::config::FenceStackSide::Right))));
    st.cfg.fences.monitor_stacks.get_mut("primary").unwrap().side = smooth_core::config::FenceStackSide::Right;
    let right_rows = items(&st, 1, &Menu::Fence(0));
    assert!(right_rows.iter().flatten().any(|r| r.label == "停靠到左侧" && matches!(r.act, Act::FenceStackSide(0, smooth_core::config::FenceStackSide::Left))));
}
