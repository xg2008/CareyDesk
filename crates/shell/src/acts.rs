//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, media, net, notify, power, tools, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn act(&mut self, a: Act, at: At) {
        let (front, full, down) = self.st.desktop.take_focus(self.st.active);
        // A menu is gone once something was chosen from it.
        let source = self.shown.menu.as_ref().filter(|p| at.slot == Slot::Menu && p.from.w > 0.0).map(|p| p.from);
        if at.slot == Slot::Menu {
            if matches!(a, Act::Set(_)) {
                self.dismiss_menu();
            } else {
                self.close_menu();
            }
        }
        if let Act::App(id) = &a {
            self.st.read_app(id);
            self.dirty |= topic::APPS;
        }
        match a {
            Act::Arrange(action) => self.layout_action(action, at.monitor),
            Act::Energy(action) => self.power_action(action, at),
            Act::Organize(action) => {
                use crate::drawer::Action::*;
                match action {
                    Filter => self.st.drawer.only ^= true,
                    Manage => self.st.drawer.manage ^= true,
                    Refresh => jobs::apps(&self.link),
                    Move(id, name) => {
                        let installed = self.st.apps.clone();
                        self.set(move |c| {
                            let canonical = crate::pin_heal::normalize_pin(&mut c.bar, &id, &installed);
                            c.bar.drawer_groups.insert(canonical, name);
                        });
                        self.save();
                    }
                    Save => self.submit(Field::DrawerName),
                }
                self.dirty |= topic::VIEW;
            }
            Act::RestartDesk => {
                if let Ok(path) = std::env::current_exe() {
                    if std::process::Command::new(path).arg("--restart-after").arg(std::process::id().to_string()).spawn().is_ok() {
                        self.quit();
                    }
                }
            }
            Act::SelectCatalogApp(i) => self.select_catalog_app(i),
            Act::InstallCatalogApp(i) => self.install_catalog_app(i, at, source),
            Act::Music => {
                let path = crate::app_picker::default_player(&self.st).to_owned();
                if self.st.picker.music_paths().any(|p| p == &path) || std::path::Path::new(&path).is_file() {
                    self.close(false);
                    util::thread("music-launch", move || {
                        apps::launch(&path, false);
                    });
                } else {
                    self.act(Act::Open(What::Menu(Menu::Players)), at);
                }
            }
            Act::Drawer => self.toggle_drawer(at),
            Act::EmptyBin => util::thread("empty-bin", crate::dock::empty_bin),
            Act::Console(tool) => {
                self.close(false);
                util::thread("console", move || {
                    tool.launch(|exe| std::process::Command::new(exe).spawn().is_ok());
                });
            }
            Act::TimerView(countdown) => {
                self.st.timer_view = (self.st.timer_view != Some(countdown)).then_some(countdown);
                self.set_field((self.st.timer_view == Some(true) && self.st.timer.is_none()).then_some(Field::Timer));
                self.dirty |= topic::VIEW;
            }
            Act::Stopwatch => {
                if let Some(start) = self.st.stopwatch.take() {
                    self.st.elapsed += start.elapsed();
                } else {
                    self.st.stopwatch = Some(Instant::now());
                }
                self.dirty |= topic::TIMER;
            }
            Act::ResetWatch => {
                self.st.stopwatch = None;
                self.st.elapsed = Duration::ZERO;
                self.dirty |= topic::TIMER;
            }
            Act::StartCountdown => self.submit(Field::Timer),
            Act::DownloadWallpapers => {
                self.st.pack_status = "正在下载并校验壁纸包…";
                self.dirty |= topic::VIEW;
                crate::update::download_wallpapers(&self.link);
            }
            Act::Browse(purpose) => {
                if matches!(purpose, crate::pick::Purpose::SyncFolder) {
                    self.st.sync.choosing_folder = true;
                }
                crate::pick::browse(self.link.clone(), purpose)
            }
            Act::Convert(target) => self.convert(target),
            Act::Sync(action) => self.sync_action(action),
            Act::Arroxy => self.portable(false),
            Act::Project(action) => self.project_action(action),
            Act::AddFence => self.add_fence(),
            Act::FencePage(i, next) => {
                let page = self.st.fence_pages.entry(i).or_default();
                *page = if next { page.saturating_add(1) } else { page.saturating_sub(1) };
                self.dirty |= topic::LISTS;
            }
            Act::FenceStow(i) => self.toggle_fence_stow(i),
            Act::FenceStowAll(stowed) => self.stow_all_fences(stowed),
            Act::FenceStackSide(i, side) => self.switch_fence_stack_side(i, side),
            Act::FenceOrganize => self.organize_fences_action(),
            Act::FenceUndoOrganize => self.undo_organize_fences_action(),
            Act::FenceSort(i, sort) => {
                self.st.fence_pages.insert(i, 0);
                self.set(move |c| {
                    if let Some(z) = c.fences.zones.get_mut(i) {
                        z.sort = sort;
                    }
                });
            }
            Act::FenceOpenFolder(i) => {
                let desktop = crate::project::desktop().ok();
                if let Some(target) = self.st.cfg.fences.zones.get(i).and_then(|z| crate::fences::open_target(z, desktop.as_deref())) {
                    self.expect();
                    self.close(false);
                    util::thread("fence-open-folder", move || {
                        tools::launch_files(Some(&target));
                    });
                } else {
                    self.say("无法打开目录", "当前收纳区尚未关联有效目录");
                }
            }
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                if matches!(m, Menu::Clash) {
                    self.bridge.publish(&self.st, &self.screens, Some(at.monitor), None);
                }
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                if matches!(m, Menu::Players | Menu::Cloud) {
                    jobs::apps(&self.link);
                }
                let nested = matches!(
                    m,
                    Menu::Players | Menu::Cloud | Menu::InstallCatalogApp(_) | Menu::Material | Menu::DrawerTile(_) | Menu::Group(_) | Menu::AppGroup(_) | Menu::Bind(_) | Menu::Plans | Menu::FenceSort(_)
                );
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y);
                if nested {
                    if let Some(p) = &mut self.shown.menu {
                        p.from = source.or_else(|| self.shown.panel.as_ref().filter(|v| v.monitor == at.monitor && !matches!(at.slot, Slot::Bar(_))).map(|v| v.from)).unwrap_or(at.from);
                    }
                } else if matches!(at.slot, Slot::Bar(_)) {
                    if let Some(p) = &mut self.shown.menu {
                        p.from = at.from;
                    }
                }
            }
            Act::Open(w) if matches!(at.slot, Slot::TopBar | Slot::TopIsland) => {
                if self.panel_backgrounded && self.shown.panel.as_ref().is_some_and(|p| p.monitor == at.monitor && crate::overlay::same_entry(&p.what, &w)) {
                    self.bring_panel_to_front(at.monitor);
                } else {
                    self.open_top(w, at.monitor, at.from);
                }
            }
            Act::Open(w) => {
                if self.panel_backgrounded && self.is_open(&w, at.monitor) {
                    self.bring_panel_to_front(at.monitor);
                } else {
                    let from = (matches!(at.slot, Slot::Bar(_)) || matches!(w, What::Windows(_))).then_some(at.from);
                    self.open(w, Some(at.monitor), from);
                }
            }
            Act::Toggle(w) => {
                let same_mon = self.shown.panel.as_ref().is_some_and(|p| p.monitor == at.monitor);
                match crate::overlay::resolve_entry_toggle(self.panel(), same_mon, self.soft, self.panel_backgrounded, &w) {
                    crate::overlay::EntryToggleOutcome::BringToFront => self.bring_panel_to_front(at.monitor),
                    crate::overlay::EntryToggleOutcome::Close => self.close(true),
                    crate::overlay::EntryToggleOutcome::Open => {
                        if matches!(at.slot, Slot::TopBar | Slot::TopIsland) {
                            return self.open_top(w, at.monitor, at.from);
                        }
                        let from = matches!(at.slot, Slot::Bar(_)).then_some(at.from).or(source);
                        self.open(w, Some(at.monitor), from)
                    }
                }
            }
            Act::Close => self.close(true),

            Act::App(id) if crate::careydesk::is_clash(&self.st, &id) => self.clash(at, front, down),
            Act::App(id) => self.app(&id, at.monitor, front),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), source.or(Some(at.from))),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                if crate::drawer::dock_locked(&self.st, &id) {
                    return;
                }
                let mut v = self.st.pins().to_vec();
                let installed = self.st.apps.clone();
                if !v.contains(&id) {
                    v.push(id.clone());
                }
                self.set(move |c| {
                    c.bar.pins = Some(v);
                    let canonical = crate::pin_heal::normalize_pin(&mut c.bar, &id, &installed);
                    c.bar.hidden_apps.retain(|p| p != &id && p != &canonical);
                });
            }
            Act::Unpin(id) => {
                if crate::drawer::dock_locked(&self.st, &id) {
                    return;
                }
                if self.panel() == Some(&What::Drawer) {
                    if let Some(task) = self.st.tasks.iter().find(|t| t.id == id && !t.windows.is_empty()) {
                        self.st.drawer.removed.insert(id.clone(), task.windows.clone());
                    }
                }
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                let handles =
                    if id == crate::dock::FOLDERS { self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.hwnd).collect() } else { self.windows_of(&id, at.monitor) };
                for h in handles {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => crate::exit_app::app(&self.st, &id, self.link.clone()),
            Act::EndProcess(pid, key) => {
                if self.st.tray.iter().any(|t| t.pin_key == key && tray::owner_pid(t) == pid) {
                    crate::exit_app::tray(pid, self.link.clone());
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        self.st.dock_paused = matches!(at.slot, Slot::Bar(_)) && t.playing;
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => {
                self.close(false);
                util::thread("edit", move || {
                    util::edit(&p);
                });
            }
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                    self.st.stash.items.sort_by_key(|i| !i.pinned);
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear_history();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                self.dismiss(id);
                match note {
                    Some(n) if n.is_t3() => {
                        if let Some(hwnd) = self.st.wins.iter().find(|w| notify::t3_window(w)).map(|w| w.hwnd) {
                            self.close(false);
                            wins::activate(hwnd);
                        } else if let Some(id) = self.st.t3().map(|app| app.id.clone()) {
                            self.show(&id);
                        } else if let Some(link) = n.link {
                            self.act(Act::Url(link), at);
                        } else {
                            self.launch(n.aumid, false);
                        }
                    }
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                power::set_mode(m);
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.st.plans = power::plans();
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                if self.st.tray.get(i).is_some_and(crate::careydesk::clash_tray) {
                    return self.clash(at, front, down);
                }
                if let Some(t) = self.st.tray.get(i) {
                    let pid = tray::owner_pid(t);
                    if !wins::is_shell(pid) {
                        let handles: Vec<_> = self.st.wins.iter().filter(|w| w.pid == pid && wins::exists(w.hwnd)).map(|w| w.hwnd).collect();
                        if self.toggle_windows(&handles, front, None) {
                            return;
                        }
                    }
                }
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::ToggleUninstallData => {
                self.st.uninstall_data ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::ConfirmRemoval => {
                if self.panel() == Some(&What::ConfirmUninstall) && !self.st.update.busy() {
                    match crate::install::start_uninstall(self.st.uninstall_data) {
                        Ok(()) => self.quit(),
                        Err(e) => self.say(&e.to_string(), ""),
                    }
                }
            }
            Act::TaskManager if self.st.cfg.tools.use_argus => self.portable(true),
            Act::Url(ref u) if u == "taskmgr.exe" && self.st.cfg.tools.enable_task_manager && self.st.cfg.tools.use_argus => self.portable(true),
            Act::Files if matches!(at.slot, Slot::Bar(_)) && self.toggle_windows(&self.windows_of(crate::dock::FOLDERS, at.monitor), front, None) => {}
            Act::Files | Act::TaskManager | Act::DiskAnalyzer | Act::DiskCleaner | Act::PhotoViewer => {
                self.expect();
                self.close(false);
                let launch: fn() -> bool = match a {
                    Act::Files => || tools::launch_files(None),
                    Act::TaskManager => tools::launch_task_manager,
                    Act::DiskAnalyzer => || tools::launch_disk_analyzer(None),
                    Act::PhotoViewer => tools::open_photo_viewer,
                    _ => tools::launch_disk_cleaner,
                };
                util::thread("companion", move || {
                    launch();
                });
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let prefs = self.st.cfg.tools.clone();
                util::thread("open", move || {
                    let path = std::path::Path::new(&u);
                    if u == "taskmgr.exe" && prefs.enable_task_manager {
                        tools::launch_task_manager();
                    } else if path.is_absolute() && prefs.use_carey_files && path.is_dir() {
                        tools::launch_files(Some(path));
                    } else if path.is_absolute() && prefs.photo_viewer_default && tools::is_image_path(path) && path.is_file() {
                        tools::launch_photo_viewer(path);
                    } else {
                        util::open(&u);
                    }
                });
            }
            Act::Workbench(u) => {
                self.expect();
                self.close(false);
                let anchor = self.anchor_px(at);
                let kind = crate::careydesk::DockToolKind::from_url(&u);
                crate::careydesk::open_dock_tool(kind, anchor, front);
            }
            Act::CareyClash => self.clash(at, front, down),
            Act::RefreshHub => {
                self.st.hub_msg = "正在同步今日分工与媒体工作台…".into();
                self.dirty |= topic::VIEW;
                crate::careydesk::spawn_hub_refresh(&self.link);
            }
            Act::OpenCareyDockInT3 => {
                self.expect();
                self.close(false);
                let t3_id = self.st.t3().map(|a| a.id.clone());
                crate::careydesk::open_in_t3_and_web(t3_id, "http://127.0.0.1:4399/".into(), false);
            }
            Act::DispatchTask(date, task_id) => {
                let existing_thread = self.st.hub.tasks.iter().find(|t| t.id == task_id).map(|t| t.dispatched_thread_id.clone()).unwrap_or_default();
                let t3_id = self.st.t3().map(|a| a.id.clone());
                self.st.hub_msg = if existing_thread.is_empty() { "正在一键生成提示词并跳转 T3 对话…".into() } else { "正在跳转已安排的 T3 对话…".into() };
                self.dirty |= topic::VIEW;
                self.expect();
                self.close(false);
                crate::careydesk::dispatch_workbench_task(date, task_id, existing_thread, t3_id, self.link.clone());
            }
            Act::OpenMediaFeature(idx) => {
                let url = crate::careydesk::MEDIA_MODULES.get(idx).map(|(_, u)| (*u).to_string()).unwrap_or_else(|| "http://127.0.0.1:4399/media".into());
                let t3_id = self.st.t3().map(|a| a.id.clone());
                self.expect();
                self.close(false);
                crate::careydesk::open_in_t3_and_web(t3_id, url, true);
            }
            Act::OpenMediaArticle(art_id, _title) => {
                let url = format!("http://127.0.0.1:4399/media#tab=4&topic={art_id}");
                let t3_id = self.st.t3().map(|a| a.id.clone());
                self.expect();
                self.close(false);
                crate::careydesk::open_in_t3_and_web(t3_id, url, true);
            }
            Act::CatSelect(idx) => {
                self.st.cat_selected = idx.min(self.st.cfg.bar.categories.len().saturating_sub(1));
                let cur_name = self.st.cfg.bar.categories.get(self.st.cat_selected).map(|c| c.name.clone()).unwrap_or_default();
                self.st.drafts.insert(Field::CategoryRename, TextBox::new(&cur_name));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::CatAdd => {
                let name = self.st.draft(Field::CategoryNew).trim().to_string();
                if name.is_empty() {
                    self.say("请先输入分类名称", "");
                    return;
                }
                let Some(slot) = self.st.cfg.bar.next_free_custom_slot() else {
                    self.say("自定义分类已达上限（4 个）", "可先删除或改名现有自定义分类");
                    return;
                };
                self.st.drafts.insert(Field::CategoryNew, TextBox::default());
                let new_idx = self.st.cfg.bar.categories.len();
                let new_name = name.clone();
                self.set(move |c| {
                    c.bar.categories.push(smooth_core::config::CustomCategory { slot, name: new_name, enabled: true, customized: true, apps: vec![] });
                    c.bar.sync_category_order();
                });
                self.st.cat_selected = new_idx.min(self.st.cfg.bar.categories.len().saturating_sub(1));
                self.st.drafts.insert(Field::CategoryRename, TextBox::new(&name));
                self.dirty |= topic::VIEW | topic::EDIT | topic::APPS;
            }
            Act::CatRename(idx) => {
                let new_name = self.st.draft(Field::CategoryRename).trim().to_string();
                if new_name.is_empty() {
                    return;
                }
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get_mut(idx) {
                        for group in c.bar.drawer_groups.values_mut().filter(|v| **v == cat.name) {
                            *group = new_name.clone();
                        }
                        cat.name = new_name;
                    }
                });
            }
            Act::CatDelete(idx) => {
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get(idx) {
                        if matches!(
                            cat.slot,
                            smooth_core::config::Island::DeskCustom1 | smooth_core::config::Island::DeskCustom2 | smooth_core::config::Island::DeskCustom3 | smooth_core::config::Island::DeskCustom4
                        ) {
                            c.bar.drawer_groups.retain(|_, name| *name != cat.name);
                            c.bar.categories.remove(idx);
                            c.bar.sync_category_order();
                        }
                    }
                });
                self.st.cat_selected = self.st.cat_selected.min(self.st.cfg.bar.categories.len().saturating_sub(1));
                let cur_name = self.st.cfg.bar.categories.get(self.st.cat_selected).map(|c| c.name.clone()).unwrap_or_default();
                self.st.drafts.insert(Field::CategoryRename, TextBox::new(&cur_name));
                self.dirty |= topic::VIEW | topic::EDIT | topic::APPS;
            }
            Act::CatMove(idx, delta) => {
                let len = self.st.cfg.bar.categories.len();
                let target = (idx as i32 + delta).clamp(0, len.saturating_sub(1) as i32) as usize;
                if target != idx && idx < len {
                    self.set(move |c| {
                        let item = c.bar.categories.remove(idx);
                        c.bar.categories.insert(target, item);
                        c.bar.sync_category_order();
                    });
                    self.st.cat_selected = target;
                }
            }
            Act::CatToggle(idx) => {
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get_mut(idx) {
                        cat.enabled ^= true;
                    }
                    c.bar.sync_category_order();
                });
            }
            Act::CatAppAdd(idx, app_id) => {
                let Some(materialized) = crate::drawer::settings_groups(&self.st).into_iter().nth(idx) else { return };
                let installed = self.st.apps.clone();
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get_mut(idx) {
                        if !cat.customized {
                            cat.apps = materialized;
                            cat.customized = true;
                        }
                        c.bar.drawer_groups.insert(app_id.clone(), cat.name.clone());
                        if !cat.apps.contains(&app_id) {
                            cat.apps.push(app_id.clone());
                        }
                    }
                    crate::pin_heal::normalize_pin(&mut c.bar, &app_id, &installed);
                });
            }
            Act::CatAppRemove(idx, app_id) => {
                let Some(materialized) = crate::drawer::settings_groups(&self.st).into_iter().nth(idx) else { return };
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get_mut(idx) {
                        if !cat.customized {
                            cat.apps = materialized;
                            cat.customized = true;
                        }
                        c.bar.drawer_groups.remove(&app_id);
                        cat.apps.retain(|x| x != &app_id);
                    }
                });
            }
            Act::CatAppMove(idx, app_id, delta) => {
                let Some(materialized) = crate::drawer::settings_groups(&self.st).into_iter().nth(idx) else { return };
                self.set(move |c| {
                    if let Some(cat) = c.bar.categories.get_mut(idx) {
                        cat.apps = materialized;
                        cat.customized = true;
                        c.bar.app_order.retain(|x| !cat.apps.contains(x));
                        if let Some(pos) = cat.apps.iter().position(|x| x == &app_id) {
                            let target = (pos as i32 + delta).clamp(0, cat.apps.len().saturating_sub(1) as i32) as usize;
                            if target != pos {
                                let item = cat.apps.remove(pos);
                                cat.apps.insert(target, item);
                            }
                        }
                    }
                });
            }
            Act::CatResetDefaults => {
                self.set(|c| {
                    c.bar.drawer_groups.clear();
                    c.bar.app_order.clear();
                    c.bar.categories = smooth_core::config::Bar::default_categories();
                    c.bar.sync_category_order();
                });
                self.st.cat_selected = 0;
                let cur_name = self.st.cfg.bar.categories.first().map(|c| c.name.clone()).unwrap_or_default();
                self.st.drafts.insert(Field::CategoryRename, TextBox::new(&cur_name));
                self.dirty |= topic::VIEW | topic::EDIT | topic::APPS;
            }
            Act::RefreshFolders => {
                crate::careydesk::spawn_folder_scan(&self.link);
            }
            Act::ImeToggleCnEn => {
                crate::careydesk::toggle_ime_cn_en();
                self.st.ime = crate::careydesk::query_ime_status();
                self.dirty |= topic::VIEW;
            }
            Act::ImeToggleShape => {
                crate::careydesk::toggle_ime_full_shape();
                self.st.ime = crate::careydesk::query_ime_status();
                self.dirty |= topic::VIEW;
            }
            Act::ImeTogglePunct => {
                crate::careydesk::toggle_ime_punct();
                self.st.ime = crate::careydesk::query_ime_status();
                self.dirty |= topic::VIEW;
            }
            Act::ImeToggleCaps => {
                crate::careydesk::toggle_caps_lock();
                self.st.ime = crate::careydesk::query_ime_status();
                self.dirty |= topic::VIEW;
            }
            Act::ImeSwitchLayout => {
                crate::careydesk::switch_ime_layout();
            }
            Act::LyricsOffset(delta) => {
                let key = self.st.lyrics_key.clone();
                if !key.is_empty() {
                    self.st.lyrics_notice = None;
                    self.set(|c| {
                        let offset = c.lyrics.track_offsets.entry(key).or_default();
                        *offset = if delta == 0 { c.lyrics.default_offset_ms.saturating_neg() } else { offset.saturating_add(delta) };
                    });
                }
            }
            Act::ReloadLyrics => self.load_lyrics(true),
            Act::ImportQishuiShare | Act::ImportLrc => self.import_lyrics(None, matches!(a, Act::ImportLrc)),
            Act::ReturnDesktop | Act::ToggleShowDesktop => {
                self.close(false);
                self.st.desktop.toggle(at.monitor, self.st.cfg.bar.desktop_scope, front, full);
                self.after(Tick::Desktop, 150);
                self.dirty |= topic::VIEW;
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
        }
    }

    fn anchor_px(&self, at: At) -> crate::careydesk::AnchorPx {
        if let Some(s) = self.screen(at.monitor) {
            let k = s.scale;
            let icon_cx = s.m.x + (at.from.cx() * k).round() as i32;
            let bar_top = s.m.y + s.m.h - ((crate::layout::STRIP + 4.0) * k).round() as i32;
            use windows::Win32::Graphics::Gdi::*;
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let r = if unsafe { GetMonitorInfoW(HMONITOR(at.monitor as _), &mut info) }.as_bool() {
                info.rcWork
            } else {
                windows::Win32::Foundation::RECT { left: s.m.x, top: s.m.y, right: s.m.x + s.m.w, bottom: s.m.y + s.m.h }
            };
            crate::careydesk::AnchorPx { icon_cx, bar_top, work_left: r.left, work_top: r.top, work_right: r.right, work_bottom: r.bottom }
        } else {
            crate::careydesk::AnchorPx { icon_cx: 960, bar_top: 1000, work_left: 0, work_top: 0, work_right: 1920, work_bottom: 1080 }
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    fn clash(&mut self, at: At, front: isize, down: Instant) {
        self.yield_panel_for_other_app(None);
        let icon = crate::careydesk::find_careyclash_tray(&self.st);
        let app = crate::careydesk::find_careyclash_app_id(&self.st);
        let toggle = move |anchor| crate::careydesk::toggle_clash(anchor, icon, app, down, front);
        self.bridge.publish(&self.st, &self.screens, Some(at.monitor), Some(Box::new(toggle)));
    }
    fn app(&mut self, id: &str, monitor: isize, front: isize) {
        let mut handles = self.windows_of(id, monitor);
        handles.retain(|&h| wins::exists(h));
        if self.toggle_windows(&handles, front, Some(id)) {
            return;
        }
        if id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
            self.expect();
            self.yield_panel_for_other_app(None);
            util::thread("explorer", || {
                util::run("explorer.exe", "", false);
            });
        } else {
            self.launch(id.to_string(), false);
        }
    }
    fn toggle_windows(&mut self, windows: &[isize], front: isize, id: Option<&str>) -> bool {
        let Some(&first) = windows.first() else { return false };
        if windows.contains(&front) && crate::desktop::visible(front) {
            self.yield_panel_for_other_app(None);
            if let Some(id) = id {
                self.poke(id, Poke::Dip);
            }
            wins::minimize(front);
        } else {
            self.yield_panel_for_other_app(Some(first));
            if let Some(id) = id {
                self.poke(id, Poke::Hop(STEP));
            }
            wins::activate(first);
        }
        true
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.yield_panel_for_other_app(Some(w));
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.yield_panel_for_other_app(None);
        self.starts(&id);
        let link = self.link.clone();
        let pin_target = self.st.cfg.bar.pin_targets.get(&id).cloned();
        let installed = self.st.apps.clone();
        util::thread("launch", move || {
            let outcome = crate::pin_heal::launch_with_heal(&id, admin, pin_target.as_ref(), &installed);
            link.send(jobs::Msg::LaunchDone { id, repaired: outcome.repaired, ok: outcome.ok, reason: outcome.reason });
        });
    }
    fn toggle_drawer(&mut self, at: At) {
        self.act(Act::Toggle(What::Drawer), at);
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Search) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u64) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    fn import_lyrics(&mut self, text: Option<String>, lrc: bool) {
        self.dirty |= topic::MEDIA;
        let st = &self.st;
        if !st.cfg.lyrics.enabled || (lrc && st.lyrics_key.is_empty()) || st.lyrics_loading {
            self.st.lyrics_notice = Some(
                if !st.cfg.lyrics.enabled {
                    "请先开启同步歌词"
                } else if st.lyrics_loading {
                    "正在获取歌词，请稍后再试"
                } else {
                    "请先在音乐应用中播放歌曲"
                }
                .into(),
            );
            return;
        }
        let Some(text) = text.filter(|s| !s.is_empty()).or_else(|| match clipboard::read(self.link_host()) {
            Some(clipboard::Clip::Text(t)) if !t.trim().is_empty() => Some(t),
            _ => None,
        }) else {
            self.st.lyrics_notice = Some("请先复制分享链接或 LRC 文本".into());
            return;
        };
        let query = st.track.as_ref().map(media::Track::lyrics_query).filter(|q| !q.title.is_empty());
        self.st.lyrics_loading = true;
        self.st.lyrics_notice = Some("正在导入歌词…".into());
        if lrc {
            if let Some(query) = query {
                jobs::import_lrc(&self.link, query, text)
            }
        } else {
            jobs::import_qishui_share(&self.link, text, query)
        }
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::DrawerName => {
                if let Some(What::DrawerEdit(id, group)) = self.panel().cloned().filter(|_| !text.is_empty()) {
                    self.set(|c| {
                        let map = if group { &mut c.bar.drawer_groups } else { &mut c.bar.drawer_names };
                        map.insert(id, text);
                    });
                    self.save();
                    self.open(What::Drawer, None, None);
                }
            }
            Field::LayoutName => self.layout_action(crate::arrange::Action::Save, self.st.monitor),
            Field::Keyword => self.layout_action(crate::arrange::Action::Keyword, self.st.monitor),
            Field::FenceName => {
                if let Some(What::Project(p)) = self.panel().cloned() {
                    self.submit_project(p, &text);
                    return;
                }
                let text = crate::project::clean_name(&text);
                if let Some(What::RenameFence(i)) = self.panel().cloned().filter(|_| !text.is_empty()) {
                    self.set(|c| {
                        if let Some(z) = c.fences.zones.get_mut(i) {
                            z.title = text
                        }
                    });
                    self.close(true);
                }
            }
            Field::QishuiShare => self.import_lyrics(Some(text), false),
            Field::CountdownTitle => self.set_field(Some(Field::CountdownDate)),
            Field::CountdownDate => {
                let title = self.st.draft(Field::CountdownTitle).trim().to_owned();
                self.dirty |= topic::VIEW;
                if title.is_empty() || crate::views::desktop_widgets::days(self.st.today(), &text).is_none() {
                    self.st.countdown_error = Some("请输入标题和有效日期，格式为 2027-01-01");
                    return;
                }
                self.st.countdown_error = None;
                let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_string();
                self.set(|c| c.widgets.countdowns.push(smooth_core::config::CountdownItem { id, title, target_date: text }));
                self.st.drafts.remove(&Field::CountdownTitle);
                clear(self);
                self.set_field(None);
            }
            Field::Search | Field::Filter | Field::Clips => {}
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                let Some(e) = quickadd::parse(&text, today) else { return };
                // On another day's page a day has to be named only to mean a different one.
                let day = if f == Field::Agenda && e.day == today { self.st.day } else { e.day };
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::SyncPass => self.sync_action(crate::sync::Command::ConfirmPass),
            Field::SyncRepo | Field::SyncBranch | Field::SyncPat | Field::SyncTime | Field::TopmostKey | Field::DesktopKey | Field::Name | Field::Font | Field::Github => {
                self.set_field(None)
            }
            Field::CategoryNew => {
                let at = self.keyboard();
                self.act(Act::CatAdd, at);
            }
            Field::CategoryRename => {
                let sel = self.st.cat_selected;
                let at = self.keyboard();
                self.act(Act::CatRename(sel), at);
                self.set_field(None);
            }
            Field::CategoryAppFilter => {
                self.dirty |= topic::VIEW;
            }
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::TopmostKey if crate::dock::valid(&t) => self.set(|c| c.general.topmost_key = t),
            Field::TopmostKey => self.say("置顶快捷键格式无效", "例如 Alt + T"),
            Field::DesktopKey if crate::dock::valid(&t) => self.set(|c| c.general.desktop_key = t),
            Field::DesktopKey => self.say("快捷键格式无效", "请使用修饰键和字母、数字、空格或功能键"),
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
