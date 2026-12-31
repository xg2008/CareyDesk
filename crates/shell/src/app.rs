//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::config::{Agents, Config, Edge, Glass, Hide, Island, MotionSpeed, MotionStyle, Seat};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Cursors,
    Trail,
    Gaze,
    Backdrop,
    Layout,
    Shutdown,
    Bin,
    Desktop,
    Peek,
    Minute,
    Second,
    Lyrics,
    PlayerFrame,
    Greeting,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    FenceTip,
    FenceAnim,
    FenceMarquee,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    Folders,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<Option<bool>>,
    pub clips: Sender<()>,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Start quietly after setup or an automatic update.
    pub background: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    cursors: crate::cursors::Suite,
    trail: crate::cursor_trail::Trail,
    raw_mouse: bool,
    pointer_screen: isize,
    pointer_scale: f32,
    effects: bool,
    foreground_game: bool,
    backdrop: crate::backdrop::Engine,
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    pub drag_inputs: Vec<String>,
    pub folder_scan: bool,
    documents: jobs::Documents,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub bridge: crate::ui_bridge::Bridge,
    pub widgets: crate::desktop_widgets::DesktopWidgets,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    lyric_index: Option<usize>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    pub(crate) walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    active: bool,
    /// True while a persistent Settings/secondary page stays open behind another active app (HWND_NOTOPMOST).
    pub panel_backgrounded: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: bool,
    pub(crate) visible: bool,
    listening: bool,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
    photo_sync: Option<std::thread::JoinHandle<()>>,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

// Match CareyFiles when upgrading from a roaming profile. Future saves stay local.
pub fn load_config() -> Config {
    read_config(false)
}

fn topology(monitors: &[util::Monitor]) -> String {
    if monitors.is_empty() {
        return String::new();
    }
    let mut key = format!("{}x", monitors.len());
    for m in monitors {
        key.push_str(&format!("_{}x{}", m.w, m.h));
        if !m.primary {
            key.push_str(&format!("@{},{}", m.x, m.y));
        }
    }
    key
}

fn read_config(startup: bool) -> Config {
    let local = file("config.toml");
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).map(|dir| dir.join(smooth_core::APP).join("config.toml"));
    let mut cfg = load_profile(&local, roaming.as_deref().filter(|_| std::env::var_os("SMOOTH_HOME").is_none()), startup);
    let key = topology(&util::monitors());
    if cfg.topology != key && !key.is_empty() {
        cfg.select_display(key);
        if startup && Config::readable(&local) {
            let _ = cfg.save(&local);
        }
    }
    cfg
}

fn load_profile(local: &std::path::Path, roaming: Option<&std::path::Path>, startup: bool) -> Config {
    let path = roaming.filter(|path| !local.exists() && path.is_file()).unwrap_or(local);
    if startup {
        Config::load_at_startup(path, local)
    } else {
        Config::load(path)
    }
}

#[test]
fn setup_and_startup_respect_photo_opt_out() {
    let root = std::env::temp_dir().join(format!("careydesk-profile-test-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let local = root.join("local.toml");
    let roaming = root.join("roaming.toml");
    let enabled = || load_profile(&local, Some(&roaming), false).tools.photo_viewer_default;
    assert!(enabled());
    let off = "[tools]\nphoto_viewer_default = false\n";
    std::fs::write(&roaming, off).unwrap();
    assert!(!enabled());
    assert!(load_profile(&local, None, false).tools.photo_viewer_default);
    std::fs::write(&local, "[tools]").unwrap();
    assert!(enabled());
    std::fs::write(&local, off).unwrap();
    assert!(!enabled());
    assert_eq!(std::fs::read_to_string(&local).unwrap(), off);
    std::fs::remove_dir_all(root).unwrap();
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = read_config(!run.trial);
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        let enabled = st.cfg.tools.photo_viewer_default;
        let photo_sync = (!run.trial && std::env::var_os("SMOOTH_TEST").is_none()).then(|| {
            std::thread::spawn(move || {
                let _ = os::tools::sync_photo_viewer_default(enabled);
            })
        });
        if !run.trial && std::env::var_os("SMOOTH_TEST").is_none() {
            st.sync.saved = store::load(&file(crate::sync::PREFS));
        }
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.fence_undo_available = crate::fence_organize::snapshot_exists(&file(crate::fence_organize::SNAPSHOT_FILE));
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start_with_feedback(link.post(Msg::Track), link.post(Msg::Players), link.post(Msg::Rate)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            bridge: crate::ui_bridge::Bridge::new(),
            widgets: Default::default(),
            drag_inputs: vec![],
            folder_scan: false,
            documents: Default::default(),
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            lyric_index: None,
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            panel_backgrounded: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            game: false,
            visible: true,
            backdrop: Default::default(),
            cursors: Default::default(),
            trail: Default::default(),
            raw_mouse: false,
            pointer_screen: 0,
            pointer_scale: 1.,
            effects: false,
            foreground_game: false,
            listening: false,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            switch_all: vec![],
            pasting: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
            photo_sync,
        };
        a.tidy();
        a.look();
        a.windows();
        if a.st.stash.items.len() > smooth_core::stash::Stash::HISTORY {
            let old = a.st.stash.limit_history();
            a.forget_pictures(old);
        }
        a.build()?;
        if !run.trial && !run.hands_off {
            crate::project::desktop_icons(Some(&a.st.cfg.fences));
        }
        a.take_over();
        a.after(Tick::Bin, 1);
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        crate::careydesk::preload_brand_icons(&a.st);
        crate::careydesk::spawn_folder_scan(&a.link);
        crate::careydesk::start_registration_server(&a.link);
        crate::careydesk::start_projects_sync(&a.link);
        crate::careydesk::start_hub_sync(&a.link);
        // The IME monitor hides the system language bar and writes its registry setting.
        if !run.trial {
            crate::careydesk::start_ime_monitor(&a.link);
        }
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Backdrop, Tick::Folders, Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !a.st.cfg.general.welcomed && !run.hands_off && !run.background {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        // Do not lose a line boundary to an unrelated refresh just before the lyric tick.
        let lyric_index = self.st.lyric_index();
        let dirty = if self.lyric_index != lyric_index { dirty | topic::LYRICS } else { dirty };
        self.lyric_index = lyric_index;
        if self.st.greeting_since.is_some_and(|t| t.elapsed() < Duration::from_millis(180)) {
            self.after(Tick::Greeting, 20);
        }
        let spinning = self.visible && !self.motion.reduced && matches!(self.panel(), Some(What::Player { .. })) && self.st.track.as_ref().is_some_and(|t| t.playing);
        self.st.vinyl.update(Instant::now(), spinning && self.st.cfg.lyrics.vinyl_style);
        if spinning && (self.st.cfg.lyrics.vinyl_style || crate::views::player::line_motion(&self.st).is_some()) {
            self.after(Tick::PlayerFrame, 25);
        } else {
            self.cancel(Tick::PlayerFrame);
        }
        // Skip bar layout, accessibility publication and service polling between line changes.
        if dirty == topic::PLAYER_FRAME && spinning {
            let player_slot = if matches!(self.panel(), Some(What::Player { fullscreen: true })) { Slot::Sheet } else { Slot::Pop };
            for screen in &mut self.screens {
                if let Some(Ok(())) = screen.with(&self.st, self.motion, player_slot, |cx, s| s.update(cx, &s.what.clone(), s.rect, dirty, cx.motion.follow())) {
                    return;
                }
            }
        }
        let mut failed = self.widgets.refresh(&self.gfx, &self.st, &self.screens, &self.walls, dirty).is_err();
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        self.bridge.publish(&self.st, &self.screens, None, None);
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network);
        let stats = self.visible && self.widgets.has(smooth_core::config::DesktopWidgetKind::PerfRings) || widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let player = matches!(self.panel(), Some(What::IslandMedia | What::Player { .. }));
        let home = self.panel() == Some(&What::Home);
        let island =
            self.st.cfg.top_bar.island_lyrics && self.screens.iter().any(|s| s.surface(Slot::TopIsland).is_some()) && crate::views::topbar::content(&self.st) == crate::views::topbar::Content::Media;
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        self.cancel(Tick::Lyrics);
        if self.visible && (playing || player || island || self.widgets.has(smooth_core::config::DesktopWidgetKind::Music)) {
            if let Some(ms) = self.st.next_lyric_delay(self.lyric_index) {
                self.after(Tick::Lyrics, ms);
            }
        }
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if self.visible && (home && self.st.stopwatch.is_some() || player && playing) {
            self.after(Tick::Second, 1000);
        } else {
            self.cancel(Tick::Second);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        let need_marquee = self.visible
            && self.covered.is_empty()
            && self.st.cfg.fences.enabled
            && self.st.cfg.look.marquee
            && !self.motion.reduced
            && self.widgets.has_overflowing_stowed_bar(&self.gfx.shared, &self.st);
        if need_marquee && !self.waiting(Tick::FenceMarquee) {
            self.after(Tick::FenceMarquee, 60);
        } else if !need_marquee {
            self.cancel(Tick::FenceMarquee);
        }
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
    }

    fn sync_pointer(&mut self) {
        if self.run.trial || self.run.hands_off {
            return;
        }
        let (x, y) = util::cursor();
        let id = util::monitor_at(x, y);
        if self.pointer_screen != id {
            self.pointer_screen = id;
            self.pointer_scale = util::monitors().into_iter().find(|m| m.id == id).map_or(1., |m| m.scale.clamp(1., 3.));
        }
        let theme = crate::cursors::theme(self.st.cfg.bar.cursor, self.st.material());
        if self.cursors.sync(theme, self.pointer_scale) {
            self.after(Tick::Cursors, 40);
        }
        let allowed = crate::cursor_trail::allowed(self.visible, !self.covered.is_empty() || wins::fullscreen(wins::foreground()).is_some(), self.foreground_game, crate::cursor_trail::saver());
        self.effects = allowed && self.st.cfg.bar.cursor_trail;
        if !self.effects {
            self.trail = Default::default();
            self.cancel(Tick::Trail);
        }
        let listen = self.visible
            && (self.st.cfg.fences.enabled && self.st.cfg.fences.double_click_desktop_hide
                || self.effects
                || self.backdrop.tracking()
                || theme.is_some() && unsafe { GetSystemMetrics(SM_CMONITORS) } > 1);
        if listen != self.raw_mouse && crate::cursor_trail::listen(self.host, listen) {
            self.raw_mouse = listen;
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Cursors => self.sync_pointer(),
            Tick::Trail => {
                let next = Instant::now() + Duration::from_secs_f64(1. / 60.);
                let theme = crate::cursors::theme(self.st.cfg.bar.cursor, self.st.material()).unwrap_or_else(|| self.st.material());
                if self.effects && self.trail.frame(theme, self.pointer_scale, self.st.cfg.bar.trail_strength) {
                    self.at(Tick::Trail, next);
                }
            }
            Tick::Gaze => {
                let next = Instant::now() + Duration::from_secs_f64(1. / 60.);
                if self.visible && self.backdrop.frame() {
                    self.at(Tick::Gaze, next);
                }
            }
            Tick::Backdrop => {
                if !self.run.trial && !self.run.hands_off {
                    let active = self.visible;
                    let delay = self.backdrop.tick(&self.gfx, &self.st.cfg.bar, self.st.material(), active, &self.covered);
                    self.sync_pointer();
                    if self.backdrop.tracking() {
                        self.after(Tick::Gaze, 0);
                    }
                    if active && self.st.cfg.bar.wallpaper != smooth_core::config::WallpaperMode::Off {
                        self.after(Tick::Backdrop, delay);
                    }
                }
            }
            Tick::Layout => self.layout_retry(),
            Tick::Shutdown => self.shutdown_tick(),
            Tick::Peek => {
                if let Some(id) = self.peek_target() {
                    self.st.desktop.preview(id, self.st.active);
                    self.after(Tick::Desktop, 150);
                }
            }
            Tick::Desktop => {
                self.st.desktop.stale_preview(self.peek_target());
                if self.st.desktop.poll() {
                    self.dirty |= topic::VIEW;
                }
                if self.st.desktop.pending() {
                    self.after(Tick::Desktop, 150);
                }
            }
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.sync_minute();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Greeting => self.dirty |= topic::MEDIA,
            Tick::PlayerFrame => self.dirty |= topic::PLAYER_FRAME,
            Tick::Lyrics => {
                if self.st.lyric_index() != self.lyric_index {
                    self.dirty |= topic::LYRICS;
                } else if let Some(ms) = self.st.next_lyric_delay(self.lyric_index) {
                    self.after(Tick::Lyrics, ms);
                }
            }
            Tick::Bin => crate::dock::recycle(self.link.clone()),
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.dirty |= topic::TIMER | if matches!(self.panel(), Some(What::Home | What::IslandMedia | What::Player { .. })) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) => Some(true),
                    Some(What::Widget(Island::Cpu)) => Some(false),
                    _ => None,
                };
                let _ = self.to.stats.send(top);
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.toast.as_ref().is_some_and(|t| t.until <= now) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                if self.visible {
                    self.widgets.repair();
                }
                self.look_around();
                self.sync_pointer();
                self.after(Tick::Look, if self.st.cfg.bar.follow_mouse { 200 } else { 2000 });
            }
            Tick::Cover => taskbar::cover(),
            Tick::Tip => self.show_tip(),
            Tick::FenceTip => self.show_fence_tip(),
            Tick::FenceAnim => self.step_fence_animations(),
            Tick::FenceMarquee => self.step_fence_marquee(),
            Tick::Unhover => {
                if self.soft && !matches!(self.panel(), Some(What::PowerDialog(crate::energy::Dialog::Warning))) {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.has_dock(&self.st) && s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Folders => self.scan_folders(),
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.panel() == Some(&What::Search) {
                    let s = &self.st.cfg.search;
                    if s.doc_content_search_enabled && crate::search::document_query(&q).is_some() {
                        self.documents.request(&self.link, q.clone(), s.doc_search_roots.clone());
                    }
                    if s.files && q.chars().count() >= 2 && !q.starts_with("doc:") {
                        jobs::files(&self.link, q, if s.pinyin_search_enabled { s.doc_search_roots.clone() } else { vec![] });
                    }
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link, self.st.cfg.bar.wallpaper != smooth_core::config::WallpaperMode::Off);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => {
                self.rebuild();
                self.pointer_screen = 0;
                self.after(Tick::Backdrop, 0);
            }
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        if let Ev::Pointer(click) = e {
            if self.raw_mouse {
                if click && self.st.cfg.fences.enabled && self.st.cfg.fences.double_click_desktop_hide && self.widgets.desktop_click() {
                    self.shown.tip = None;
                    self.dirty = topic::ALL;
                }
                if self.effects {
                    if click {
                        self.trail.press();
                    }
                    self.after(Tick::Trail, 16);
                }
                if self.backdrop.tracking() {
                    self.after(Tick::Gaze, 16);
                }
                if unsafe { GetSystemMetrics(SM_CMONITORS) } > 1 {
                    let (x, y) = util::cursor();
                    if self.pointer_screen != util::monitor_at(x, y) {
                        self.after(Tick::Cursors, 0);
                    }
                }
            }
            return;
        }
        if self.widget_input(&e) {
            return;
        }
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                if on {
                    if self.panel_backgrounded {
                        if let Some(mon) = self.shown.panel.as_ref().map(|p| p.monitor) {
                            if self.screen(mon).is_some_and(|s| s.input == h) {
                                self.panel_backgrounded = false;
                                if let Some(s) = self.screen(mon) {
                                    s.raise();
                                }
                            }
                        }
                    }
                    return;
                }
                // Focus moved elsewhere (`WA_INACTIVE`):
                // Always dismiss lightweight transient popups (context menus & tooltips).
                self.close_menu();
                if self.shown.tip.take().is_some() {
                    self.dirty |= topic::VIEW;
                }
                match crate::overlay::on_window_deactivate(self.panel(), self.soft, false) {
                    crate::overlay::BlurOutcome::KeepAndDemote => {
                        let fg = wins::foreground();
                        let fg_ours = self.screens.iter().any(|s| s.input == fg || s.show == fg);
                        if let Some(mon) = self.shown.panel.as_ref().map(|p| p.monitor) {
                            self.demote_panel_behind(mon, (!fg_ours && fg != 0).then_some(fg));
                        }
                    }
                    crate::overlay::BlurOutcome::DismissPanel => {
                        self.close(false);
                    }
                    crate::overlay::BlurOutcome::DismissMenuOnly => {
                        if self.shown.panel.is_none() {
                            self.before = 0;
                        }
                    }
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard && self.panel() != Some(&What::Settings(Page::Sync)) {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.after(Tick::Backdrop, 0);
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.after(Tick::Backdrop, 0);
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => {
                self.power();
                self.after(Tick::Backdrop, 0);
            }
            Ev::Explorer => {
                self.backdrop.reset();
                self.after(Tick::Backdrop, 1000);
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
            }
            Ev::Topmost => {
                let label = crate::dock::toggle_topmost();
                self.say(label, "");
            }
            Ev::ShowDesktop => {
                self.close(false);
                let (x, y) = util::cursor();
                self.st.desktop.toggle(util::monitor_at(x, y), self.st.cfg.bar.desktop_scope, self.st.active, false);
                self.after(Tick::Desktop, 150);
                self.dirty |= topic::VIEW;
            }
            Ev::Call(Call::ToggleFences) => self.set(crate::fences::toggle),
            Ev::Call(Call::NewFence) => self.add_fence(),
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::DragFiles(files) => self.drag_inputs = if crate::convert::supported(&files) { files } else { vec![] },
            Ev::Drop(h, point, files, text) => {
                self.drag_inputs = if crate::convert::supported(&files) { files.clone() } else { vec![] };
                if !self.ring_drag(h, point, true) && !self.fence_drop(h, &files) {
                    self.dropped(h, files, text);
                }
                self.drag_inputs.clear();
            }
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            self.after(Tick::Look, 0);
            let fg = wins::foreground();
            let fg_ours = self.screens.iter().any(|s| s.input == fg || s.show == fg);
            for s in &self.screens {
                // A tray app's own popup must be free to appear over Quick settings.
                if self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    continue;
                }
                // Keep backgrounded persistent pages behind the newly activated app instead of re-raising topmost.
                if self.is_panel_backgrounded_on(s.m.id) {
                    if !fg_ours && fg != 0 {
                        s.demote(Some(fg));
                    }
                } else {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let islands: Vec<Island> = s.bar.iter().map(|b| b.0).filter(|i| i.is_icon_island()).collect();
            for i in islands {
                let _ = s.with(&self.st, self.motion, Slot::Bar(i), |cx, s| s.page.poke(cx, id, p));
            }
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        self.st.desktop.observe(h);
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.sync_read();
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn load_lyrics(&mut self, force: bool) {
        if let Some(q) = self.st.begin_lyrics(force) {
            jobs::fetch_lyrics(&self.link, q, self.st.cfg.lyrics.sources.clone(), force);
        }
        self.dirty |= topic::MEDIA;
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Bin(result) => {
                // Never accumulate workers while the Shell is waiting on a slow drive.
                if let Some(bin) = result.filter(|bin| *bin != self.st.bin) {
                    self.st.bin = bin;
                    self.dirty |= topic::VIEW;
                }
                self.after(Tick::Bin, 2000);
            }
            Msg::ExitFailed => self.say("未能完全退出", "Windows 拒绝操作或无法安全识别进程"),
            Msg::PackReady(ok) => {
                self.st.pack_status = if ok { "已校验并安装" } else { "下载或校验失败，保留原壁纸" };
                self.dirty |= topic::VIEW;
                self.after(Tick::Backdrop, 0);
            }
            Msg::WallImported(result) => match result {
                Ok(()) => {
                    self.after(Tick::Backdrop, 0);
                    self.dirty |= topic::VIEW;
                    self.say("壁纸已导入", "已保存到当前壁纸槽位");
                }
                Err(e) => self.say("导入壁纸失败", &e.to_string()),
            },
            Msg::Selected(purpose, paths) => self.selected_paths(purpose, paths),
            Msg::Converted(title, body, path) => {
                self.say(&title, &body);
                if let (Some(t), Some(path)) = (&mut self.st.toast, path) {
                    t.to = To::Output(path);
                }
            }
            Msg::Migrated(result) => self.complete_project(result),
            Msg::Synced(result) => self.synced(*result),
            Msg::VideoProgress(pct) => {
                st.video_progress = Some(pct);
                self.dirty |= topic::VIEW;
            }
            Msg::VideoDone(argus, result) => {
                st.video_progress = None;
                self.dirty |= topic::VIEW;
                if self.panel() == Some(&What::Video) {
                    self.close(false);
                }
                if let Err(e) = result {
                    if argus {
                        self.say("Argus 启动失败，尝试打开内置任务管理器", &e);
                        util::thread("task-manager", || {
                            os::tools::launch_task_manager();
                        });
                    } else {
                        self.say("视频下载工具启动失败", &e);
                    }
                }
            }
            Msg::Folders(folders, dirs, meta) => {
                self.folder_scan = false;
                if st.folders != folders || st.fence_dirs != dirs || st.fence_meta != meta {
                    st.fence_dirs = dirs;
                    st.fence_meta = meta;
                    st.folders = folders;
                    self.dirty |= topic::LISTS;
                }
            }
            Msg::CopiedIntoFence(count, failed) => {
                self.say("分区收纳", &format!("已复制 {count} 项，跳过 {failed} 项"));
                self.after(Tick::Folders, 0);
            }
            Msg::Key(k) => self.key(k),
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Rate(rate) => match rate {
                Some(_) => self.dirty |= topic::MEDIA,
                None => self.say("当前播放器不支持外部调速", ""),
            },
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                let was_playing = st.track.as_ref().is_some_and(|t| t.playing || st.dock_paused);
                if t.as_ref().is_none_or(|t| t.stopped || t.playing) || t.as_ref().map(|t| &t.app) != st.track.as_ref().map(|t| &t.app) {
                    st.dock_paused = false;
                }
                st.track = t;
                if was_playing && !self.motion.reduced && !st.track.as_ref().is_some_and(|t| t.playing || st.dock_paused) {
                    st.greeting_since = Some(Instant::now());
                }
                self.dirty |= topic::MEDIA;
                self.load_lyrics(false);
            }
            Msg::Lyrics(key, sources, lyrics) => {
                if !st.finish_lyrics(&key) {
                    return;
                }
                // Several moves during one slow lookup require just one retry with the final order.
                if sources != st.cfg.lyrics.sources {
                    self.load_lyrics(true);
                    return;
                }
                st.lyrics_notice = None;
                st.lyrics = lyrics;
                self.dirty |= topic::MEDIA;
            }
            Msg::LyricsImported(key, result) => {
                if !st.finish_lyrics(&key) {
                    return;
                }
                st.lyrics_notice = Some(match result {
                    Ok(lyrics) => {
                        let notice = format!("已缓存《{}》的歌词", lyrics.title);
                        if !key.is_empty() {
                            st.lyrics = Some(lyrics);
                        }
                        notice
                    }
                    Err(message) => message,
                });
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.activated();
                self.look_around();
                self.tray_foreground(false);
            }
            Msg::Windows(wins::Change::Moved) => self.look_around(),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(s, top) => {
                st.cpu.push_back(s.cpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => {
                if self.panel() != Some(&What::Settings(Page::Sync)) {
                    self.copied(c);
                }
            }
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:") || k.starts_with("carey:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Picker(event) => self.picker_event(event),
            Msg::Apps(v, classes) => {
                if st.apps == v && st.drawer.installed == classes {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.drawer.installed = classes;
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::LaunchDone { id, repaired, ok, reason } => self.handle_launch_done(id, repaired, ok, reason),
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.drawer_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.drawer_pins = start.or(c.bar.drawer_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name, class) => {
                st.drawer.live.insert(exe.clone(), class);
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.cfg.search.files && st.draft(Field::Search).trim() == q {
                    crate::search::merge_files(st, &q, v, vec![]);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Documents(q, v) => {
                if st.cfg.search.doc_content_search_enabled && st.draft(Field::Search).trim() == q {
                    crate::search::merge_files(st, &q, vec![], v);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS | topic::NET;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::AiFolders(v) => {
                if st.ai_folders != v {
                    st.ai_folders = v;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::AiProjects(v) => {
                if st.ai_projects != v {
                    st.ai_projects = v;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::Ime(v) => {
                if st.ime != v {
                    st.ime = v;
                    self.dirty |= topic::VIEW | topic::CLOCK;
                }
            }
            Msg::HubData(snap) => {
                if st.hub != snap {
                    st.hub = snap;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::HubStatus(msg) => {
                st.hub_msg = msg;
                self.dirty |= topic::VIEW;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        smooth_core::i18n::set_lang(cfg.general.language, sys.polish);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        self.st.pal = crate::tactile3d::palette(self.st.material());
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        self.widgets.restyle();
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if needs_all_screens(&self.st.cfg) => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self) -> Result<()> {
        let key = topology(&util::monitors());
        if !key.is_empty() && self.st.cfg.topology != key {
            self.st.cfg.select_display(key);
            self.st.arrangement = Default::default();
            self.st.fence_pages.clear();
            self.unsaved.config = true;
            self.after(Tick::Save, 400);
            self.after(Tick::Folders, 0);
        }
        self.widgets = Default::default();
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        self.st.mouse_screen = self.st.main;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:") || k.starts_with("carey:"));
        }
        self.restyle();
        self.reserve();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        self.dirty = topic::ALL;
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        self.start_over();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    pub fn start_over(&mut self) {
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.grab = crate::input::Grab::None;
        self.st.desktop.hover_changed(None);
        self.st.desktop.end_peek();
        self.covered.clear();
        self.after(Tick::Look, 0);
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        if !crate::dock::bind(self.host, (on && !self.run.hands_off && g.desktop_enabled).then_some(g.desktop_key.as_str())) {
            self.say("回桌面快捷键不可用", "请在快捷键设置中更换组合键");
        }
        let g = &self.st.cfg.general;
        if !crate::dock::bind_key(self.host, crate::dock::TOPMOST, (on && !self.run.hands_off && g.topmost_enabled).then_some(&g.topmost_key)) {
            self.say("置顶快捷键不可用", "请更换组合键");
        }
        let g = &self.st.cfg.general;
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::ALT_TAB.store(on && g.alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        let search = &self.st.cfg.search;
        let ms = if on && search.double_ctrl_enabled { search.double_ctrl_ms } else { 0 };
        keys::DOUBLE_CTRL_MS.store(ms, Relaxed);
        let ring = on && self.st.cfg.converter.ring_enabled;
        keys::CONVERT.store(ring, Relaxed);
        if on && !self.game && (g.win_key || g.alt_tab || g.media_keys || clips || ms > 0 || ring) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && c.general.replace_taskbar && !self.run.trial;
        for s in &mut self.screens {
            let hidden = self.covered.contains(&s.m.id) && c.bar.hidden_by_fullscreen(&s.m.name, s.m.primary);
            s.reserve(&self.st, on && !hidden, self.run.trial);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Search) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    fn handle_launch_done(&mut self, id: String, repaired: Option<String>, ok: bool, reason: String) {
        let (rename, toast) = apply_launch_done(&mut self.st, &mut self.starting, &mut self.timers, &mut self.passing, id, repaired, ok, reason);
        if let Some((old_id, new_id)) = rename {
            self.set(move |c| {
                c.bar.rename_app_id(&old_id, &new_id);
            });
            self.dirty |= topic::APPS | topic::ICONS;
        }
        if let Some((title, body)) = toast {
            self.say(&title, &body);
        }
    }

    /// Exchange pins that cannot be started for the apps they stand for, normalize `.lnk` pins,
    /// and self-heal deleted desktop shortcuts.
    fn mend_pins(&mut self) {
        let installed = self.st.apps.clone();
        let shortcuts = self.st.shortcuts.clone();
        let mut next_bar = self.st.cfg.bar.clone();
        crate::pin_heal::mend_bar_links(&mut next_bar, &installed);
        let apps: Vec<(&str, &str)> = installed.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend_vec = |v: &[String]| smooth_core::tasks::mend(v, &shortcuts, &apps);
        if let Some(old_pins) = next_bar.pins.clone() {
            for old in &old_pins {
                if let Some(new_id) = smooth_core::tasks::mend(std::slice::from_ref(old), &shortcuts, &apps).into_iter().next() {
                    if new_id != *old {
                        next_bar.rename_app_id(old, &new_id);
                    }
                }
            }
            next_bar.pins = Some(mend_vec(&old_pins));
        }
        if let Some(old_start) = next_bar.drawer_pins.clone() {
            next_bar.drawer_pins = Some(mend_vec(&old_start));
        }
        self.st.taskbar_pins = crate::drawer::default_pins(&self.st);
        if next_bar != self.st.cfg.bar {
            self.set(move |c| {
                c.bar = next_bar;
            });
        }
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let pins = st.pins().to_vec();
        let mut owner = HashMap::new();
        for w in &list {
            if crate::dock::folder_window(&w.exe, &wins::class(util::hwnd(w.hwnd))) {
                owner.insert(w.hwnd, crate::dock::FOLDERS.to_owned());
                continue;
            }
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let pinned_exe = (!w.exe.is_empty())
                .then(|| {
                    pins.iter()
                        .find(|p| {
                            p.eq_ignore_ascii_case(&w.exe)
                                || st.cfg.bar.pin_targets.get(*p).is_some_and(|lt| lt.args.trim().is_empty() && lt.exe.eq_ignore_ascii_case(&w.exe))
                        })
                        .cloned()
                })
                .flatten();
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or(pinned_exe).or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let mut tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        crate::drawer::reconcile(&mut st.drawer.removed, &mut tasks);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        st.sync_read();
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        if self.st.cfg.bar.follow_mouse {
            let (x, y) = self.pointer();
            let id = util::monitor_at(x, y);
            if self.st.mouse_screen != id && self.screen(id).is_some() && self.panel().is_none() {
                self.st.mouse_screen = id;
                self.revealed = None;
                self.reserve();
                self.dirty |= topic::VIEW;
            }
        }
        let front = wins::foreground();
        let front_full = wins::fullscreen(front);
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // A floating control strip can sit above a fullscreen player.
            if front_full == Some(s.m.id) || self.st.wins.iter().filter(|w| w.monitor == s.m.id && w.hwnd != front).any(|w| wins::fullscreen(w.hwnd) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
        let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| !e.is_empty() && exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
        let exclusive = wins::game_running();
        self.foreground_game = known || exclusive;
        let game = self.st.cfg.games.step_aside && !covered.is_empty() && (wins::fullscreen(front).is_some() && known || exclusive);
        let was_game = self.game;
        if game != self.game {
            self.game = game;
            if game {
                if self.shown.panel.iter().chain(&self.shown.menu).any(|p| covered.contains(&p.monitor)) {
                    self.close(false);
                }
                keys::stop();
            } else {
                self.take_over();
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None);
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        if self.covered != covered || game != was_game {
            self.after(Tick::Backdrop, 0);
            for s in &self.screens {
                let hide = !crate::views::topbar::enabled(&self.st, s.m.id) || self.st.cfg.top_bar.hide_in_fullscreen;
                let full = covered.contains(&s.m.id) && self.st.cfg.bar.hidden_by_fullscreen(&s.m.name, s.m.primary);
                s.fullscreen_bar(full);
                s.vanish(full && hide);
            }
            self.dirty |= topic::VIEW;
            let blocked = |p: &Panel| {
                covered.contains(&p.monitor)
                    && if p.top { self.st.cfg.top_bar.hide_in_fullscreen } else { self.screen(p.monitor).is_some_and(|s| self.st.cfg.bar.hidden_by_fullscreen(&s.m.name, s.m.primary)) }
            };
            if self.shown.panel.iter().chain(self.shown.menu.iter()).any(blocked) {
                self.close(false);
            }
        }
        if self.covered != covered {
            self.covered = covered;
            self.reserve();
        }
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let covered = self.covered.contains(&id);
            let m = &self.screens[n].m;
            let full = covered && self.st.cfg.bar.hidden_by_fullscreen(&m.name, m.primary);
            let transition = self.screens[n].keep_off(&self.st, covered);
            let s = &self.screens[n];
            let away = !s.has_dock(&self.st) || full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if s.has_dock(&self.st) && away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| p.top || in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Apps), _)) if w == s.input);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) || panel.is_none() && menu,
                middle: s.shows_top(&self.st) || panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: s.has_dock(&self.st) && (pointed || self.news(full)),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                let mut motion = self.motion;
                motion.reduced |= transition || full;
                self.screens[n].step_aside(&self.st, motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        if st.cfg.alerts_in_top_island() {
            return false;
        }
        st.volume_until.is_some_and(|t| t > now) || !full && (st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    pub fn is_panel_backgrounded_on(&self, monitor: isize) -> bool {
        self.panel_backgrounded
            && self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && crate::overlay::panel_persists_on_blur(&p.what, self.soft))
    }
    pub fn demote_panel_behind(&mut self, monitor: isize, behind: Option<isize>) {
        self.panel_backgrounded = true;
        self.close_menu();
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
        if let Some(s) = self.screen(monitor) {
            s.demote(behind);
        }
    }
    pub fn bring_panel_to_front(&mut self, monitor: isize) {
        self.panel_backgrounded = false;
        self.close_menu();
        if let Some(s) = self.screen(monitor) {
            s.raise();
            let h = s.input;
            if !self.run.hands_off {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|sc| sc.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Yield to another user app being activated/launched: demote persistent pages behind it instead of closing them.
    pub fn yield_panel_for_other_app(&mut self, behind: Option<isize>) {
        if let Some(p) = self.shown.panel.clone() {
            if crate::overlay::panel_persists_on_blur(&p.what, self.soft) {
                self.demote_panel_behind(p.monitor, behind);
                return;
            }
        }
        self.close(false);
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    pub fn open_top(&mut self, what: What, monitor: isize, from: Rect) {
        self.open(what, Some(monitor), Some(from));
        if let Some(p) = &mut self.shown.panel {
            p.top = true;
        }
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let parent = self.shown.panel.as_ref().filter(|p| p.monitor == monitor && from.is_none() && matches!((&p.what, &what), (What::Quick(_), What::Quick(_))));
        let top = parent.is_some_and(|p| p.top);
        let from = from.or_else(|| parent.map(|p| p.from)).or_else(|| {
            let bar = self.screen(monitor)?.surface(Slot::Bar(Island::Apps))?;
            let target = match what {
                What::Clips => &What::Home,
                What::Quick(_) => &What::Quick(Quick::Main),
                _ => &what,
            };
            let button = bar.page.out.spots.iter().find(|b| match &b.act {
                Act::Toggle(w) => w == target,
                Act::Music => matches!(what, What::IslandMedia | What::Code | What::Update | What::Player { .. }),
                Act::Drawer => matches!(what, What::Drawer | What::DrawerEdit(_, _)),
                Act::Arrange(_) => what == What::LayoutEditor,
                Act::Files => matches!(&what, What::Windows(other) if other == crate::dock::FOLDERS),
                Act::App(id) => matches!(&what, What::Windows(other) if id == other),
                _ => false,
            });
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        let fresh = self.panel() != Some(&what);
        if fresh && self.panel() == Some(&What::Settings(Page::Sync)) {
            self.st.forget_sync_input();
        }
        let was = std::mem::take(&mut self.soft);
        self.panel_backgrounded = false;
        self.shown.panel = Some(Panel { what: what.clone(), monitor, top, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if !fresh && what == What::Search {
            self.set_field(Some(Field::Search));
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if let Some(s) = self.screen(monitor) {
            s.raise();
        }
        if what != What::Switcher && !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.shown.panel = Some(Panel { what, monitor, from, top: false });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        self.st.mixer = false;
        let watch = matches!(w, What::Quick(Quick::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Project(crate::project::Panel::New(_) | crate::project::Panel::Child(_)) => {
                self.st.drafts.insert(Field::FenceName, TextBox::default());
                self.set_field(Some(Field::FenceName));
            }
            What::RenameFence(i) => {
                if let Some(zone) = self.st.cfg.fences.zones.get(*i) {
                    self.st.drafts.insert(Field::FenceName, TextBox::new(&zone.title));
                    self.set_field(Some(Field::FenceName));
                }
            }
            What::Search => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Drawer => {
                self.st.drawer.pixels = self.screen(self.st.monitor).map_or(0, |s| s.m.w);
                self.st.drawer.hover = None;
                self.refresh_apps();
            }
            What::DrawerEdit(id, group) => {
                let name = if *group { String::new() } else { self.st.cfg.bar.drawer_names.get(id).cloned().unwrap_or_else(|| self.st.app_name(id)) };
                self.st.drafts.insert(Field::DrawerName, TextBox::new(&name));
                self.set_field(Some(Field::DrawerName));
            }
            What::LayoutEditor => {
                self.refresh_apps();
                crate::arrange::prepare(&mut self.st);
            }
            What::Clips => self.open_clips(),
            What::Home => {
                self.st.timer_view = None;
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::DeskWork) => {
                self.st.hub_msg.clear();
                crate::careydesk::spawn_hub_refresh(&self.link);
            }
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::ConfirmUninstall => self.st.uninstall_data = false,
            What::Settings(page) => {
                if *page == Page::Sync && !self.st.sync.choosing_folder {
                    self.st.sync_fields();
                }
                let c = &self.st.cfg;
                for (f, t) in [
                    (Field::TopmostKey, &c.general.topmost_key),
                    (Field::DesktopKey, &c.general.desktop_key),
                    (Field::Name, &c.general.name),
                    (Field::Font, &c.look.font),
                    (Field::Github, &c.feeds.github),
                ] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                if *page == Page::Groups {
                    let sel = self.st.cat_selected.min(c.bar.categories.len().saturating_sub(1));
                    self.st.cat_selected = sel;
                    let cur_name = c.bar.categories.get(sel).map(|x| x.name.clone()).unwrap_or_default();
                    self.st.drafts.insert(Field::CategoryRename, TextBox::new(&cur_name));
                }
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        if p.what == What::Convert {
            self.st.ring = Default::default();
            self.drag_inputs.clear();
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        if !self.st.sync.choosing_folder {
            self.st.forget_sync_input();
        }
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        let was_bg = std::mem::take(&mut self.panel_backgrounded);
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        if was_bg {
            if let Some(s) = self.screen(p.monitor) {
                s.raise();
            }
        }
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) && wins::exists(self.before) {
            wins::activate(self.before);
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn dismiss_menu(&mut self) {
        self.close_menu();
        if self.shown.panel.is_none() {
            let before = std::mem::take(&mut self.before);
            let front = wins::foreground();
            if before != 0 && self.screens.iter().any(|s| s.input == front) && wins::exists(before) {
                wins::activate(before);
            }
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.st.monitor = monitor;
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, top: false, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::All(v, new, access) => {
                self.st.notes_denied = !access;
                self.st.notes = v;
                self.st.sync_read();
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, link: None });
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        if news == Some(News::Updated) {
            crate::update::sync_wallpapers_after_update(&self.link, self.st.cfg.bar.wallpaper != smooth_core::config::WallpaperMode::Off);
        }
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = smooth_core::DISPLAY_VERSION;
        if self.run.background {
            return;
        }
        match news {
            Some(News::Updated) => self.say_update(&tr("Smooth is now {}").replace("{}", own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Smooth {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link, self.st.cfg.bar.wallpaper != smooth_core::config::WallpaperMode::Off);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Smooth {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::date::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        if was.fences.zones.len() == self.st.cfg.fences.zones.len() && was.fences != self.st.cfg.fences {
            self.widgets.remember_locked(&mut self.st.cfg.fences.zones);
        }
        if let Some(mut ids) = self.st.cfg.bar.pins.take() {
            ids.retain(|id| !crate::drawer::dock_locked(&self.st, id));
            self.st.cfg.bar.pins = Some(ids);
        }
        self.st.cfg.repair();
        crate::drawer::register_groups(&mut self.st.cfg.bar);
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        if was.tools.photo_viewer_default != now.tools.photo_viewer_default {
            self.save();
            if let Some(sync) = self.photo_sync.take() {
                let _ = sync.join();
            }
            if std::env::var_os("SMOOTH_TEST").is_none() {
                let _ = os::tools::sync_photo_viewer_default(now.tools.photo_viewer_default);
            }
        } else {
            self.after(Tick::Save, 400);
        }
        if was.look.theme != now.look.theme || was.look.accent != now.look.accent || was.bar.material_mode != now.bar.material_mode || was.bar.prefer_frost != now.bar.prefer_frost {
            if self.unsaved.config {
                self.save();
            }
            if !self.unsaved.config && std::env::var_os("SMOOTH_TEST").is_none() {
                unsafe {
                    let msg = RegisterWindowMessageW(windows::core::w!("WinRustStyleChanged"));
                    if msg != 0 {
                        let _ = PostMessageW(Some(HWND_BROADCAST), msg, Default::default(), Default::default());
                    }
                }
            }
        }
        if was.look != now.look || was.bar.material_mode != now.bar.material_mode || was.bar.prefer_frost != now.bar.prefer_frost || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size
            || was.bar.edge != now.bar.edge
            || needs_all_screens(&was) != needs_all_screens(&now)
            || was.bar.all_screens != now.bar.all_screens
            || was.bar.follow_mouse != now.bar.follow_mouse
            || (was.top_bar.enabled && was.top_bar.all_screens) != (now.top_bar.enabled && now.top_bar.all_screens)
        {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.bar.reserve_space, c.bar.hide)
        };
        if was.fences != now.fences {
            if !now.fences.double_click_desktop_hide || !now.fences.enabled {
                self.widgets.reveal_all();
            }
            self.after(Tick::Cursors, 0);
            if !self.run.trial && !self.run.hands_off {
                crate::project::desktop_icons(Some(&now.fences));
            }
            self.st.fence_pages.clear();
            self.after(Tick::Folders, 0);
        }
        let policy_changed = was.bar.hide_in_fullscreen != now.bar.hide_in_fullscreen || was.bar.monitor_policies != now.bar.monitor_policies;
        if policy_changed {
            self.covered.clear();
            for screen in &self.screens {
                screen.fullscreen_bar(false);
                screen.vanish(false);
            }
        }
        if was.top_bar != now.top_bar || policy_changed {
            if policy_changed || was.top_bar.reserve_space != now.top_bar.reserve_space || was.top_bar.enabled != now.top_bar.enabled {
                self.reserve();
            }
            self.look_around();
        }
        if g(&was) != g(&now)
            || was.general.desktop_enabled != now.general.desktop_enabled
            || was.general.desktop_key != now.general.desktop_key
            || was.general.topmost_key != now.general.topmost_key
            || was.general.topmost_enabled != now.general.topmost_enabled
            || was.search.double_ctrl_enabled != now.search.double_ctrl_enabled
            || was.search.double_ctrl_ms != now.search.double_ctrl_ms
            || was.converter.ring_enabled != now.converter.ring_enabled
        {
            self.take_over();
            self.look_around();
        }
        if was.lyrics.enabled != now.lyrics.enabled || was.lyrics.sources != now.lyrics.sources {
            self.load_lyrics(was.lyrics.sources != now.lyrics.sources);
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.drawer_pins != now.bar.drawer_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.cursor != now.bar.cursor || was.bar.cursor_trail != now.bar.cursor_trail {
            self.after(Tick::Cursors, 0);
        }
        if was.bar.wallpaper_fit != now.bar.wallpaper_fit
            || was.bar.wallpaper_video != now.bar.wallpaper_video
            || was.bar.gaze != now.bar.gaze
            || was.bar.wallpaper != now.bar.wallpaper
            || was.bar.material_mode != now.bar.material_mode
            || was.bar.prefer_frost != now.bar.prefer_frost
        {
            self.after(Tick::Backdrop, 0);
        }
        if was.bar.icons != now.bar.icons
            || was.bar.magnify != now.bar.magnify
            || was.bar.icon_style != now.bar.icon_style
            || was.bar.material_mode != now.bar.material_mode
            || was.bar.prefer_frost != now.bar.prefer_frost
            || was.bar.icon_size != now.bar.icon_size
        {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        if self.raw_mouse {
            crate::cursor_trail::listen(self.host, false);
        }
        self.trail = Default::default();
        self.cursors.stop();
        self.backdrop.reset();
        crate::dock::bind(self.host, None);
        crate::dock::bind_key(self.host, crate::dock::TOPMOST, None);
        if let Some(sync) = self.photo_sync.take() {
            let _ = sync.join();
        }
        self.st.desktop.restore();
        if !self.run.trial && !self.run.hands_off {
            crate::project::desktop_icons(None);
        }
        self.screen_time();
        self.save();
        if !self.run.trial {
            crate::careydesk::set_system_ime_bar_hidden(false);
        }
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.widgets = Default::default();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

fn apply_launch_done(
    st: &mut State,
    starting: &mut Vec<(String, usize, u32)>,
    timers: &mut Vec<(Tick, Instant)>,
    passing: &mut Option<Passing>,
    id: String,
    repaired: Option<String>,
    ok: bool,
    reason: String,
) -> (Option<(String, String)>, Option<(String, String)>) {
    let mut rename = None;
    let effective_id = if let Some(new_id) = repaired {
        for entry in starting.iter_mut() {
            if entry.0 == id {
                entry.0 = new_id.clone();
            }
        }
        st.icons.borrow_mut().remove(&id);
        rename = Some((id, new_id.clone()));
        new_id
    } else {
        id
    };
    let toast = if !ok {
        starting.retain(|s| s.0 != effective_id);
        if starting.is_empty() {
            timers.retain(|t| t.0 != Tick::Hop);
        }
        *passing = None;
        timers.retain(|t| t.0 != Tick::Passing);
        let name = {
            let n = st.app_name(&effective_id);
            if n.is_empty() {
                effective_id.clone()
            } else {
                n
            }
        };
        let detail = if reason.is_empty() { "无法启动目标程序".into() } else { reason };
        Some((format!("无法打开 {name}"), detail))
    } else {
        None
    };
    (rename, toast)
}

#[test]
fn launch_failure_stops_bounce_cancels_hop_and_reports_reason() {
    let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Config::default(), look);
    let broken_lnk = r"C:\Users\carey\Desktop\T3 Code (Beta).lnk".to_string();
    let now = Instant::now();

    // 1. Single failing launch clears `starting`, cancels `Tick::Hop`, clears `passing` & `Tick::Passing`, and yields toast.
    let mut starting = vec![(broken_lnk.clone(), 0usize, 8u32)];
    let mut timers = vec![(Tick::Hop, now), (Tick::Passing, now), (Tick::Minute, now)];
    let mut passing = Some(Passing { holder: 1, before: 2, known: vec![] });
    let (rename, toast) = apply_launch_done(
        &mut st,
        &mut starting,
        &mut timers,
        &mut passing,
        broken_lnk.clone(),
        None,
        false,
        "原快捷方式或目标程序已不存在".into(),
    );
    assert!(rename.is_none());
    assert!(starting.is_empty(), "failed app must stop hopping immediately");
    assert!(!timers.iter().any(|t| t.0 == Tick::Hop), "Tick::Hop must be cancelled when no app is starting");
    assert!(passing.is_none() && !timers.iter().any(|t| t.0 == Tick::Passing), "passing state and Tick::Passing must be cleared");
    assert!(timers.iter().any(|t| t.0 == Tick::Minute), "unrelated timers stay intact");
    assert_eq!(toast, Some(("无法打开 T3 Code (Beta)".into(), "原快捷方式或目标程序已不存在".into())));

    // 2. When another app is still starting, only the failed entry is removed while Tick::Hop remains for the other.
    let mut starting = vec![(broken_lnk.clone(), 0, 8), ("Steam".into(), 0, 8)];
    let mut timers = vec![(Tick::Hop, now), (Tick::Passing, now)];
    let mut passing = Some(Passing { holder: 1, before: 2, known: vec![] });
    let (_, toast2) = apply_launch_done(&mut st, &mut starting, &mut timers, &mut passing, broken_lnk.clone(), None, false, "访问被拒绝".into());
    assert_eq!(starting.len(), 1);
    assert_eq!(starting[0].0, "Steam");
    assert!(timers.iter().any(|t| t.0 == Tick::Hop));
    assert!(passing.is_none() && !timers.iter().any(|t| t.0 == Tick::Passing));
    assert_eq!(toast2, Some(("无法打开 T3 Code (Beta)".into(), "访问被拒绝".into())));

    // 3. Repaired launch updates the starting tracking ID and returns rename pair for config persistence.
    let real_exe = r"C:\Users\carey\AppData\Local\Programs\t3code\T3 Code (Beta).exe".to_string();
    let mut starting = vec![(broken_lnk.clone(), 0, 8)];
    let mut timers = vec![(Tick::Hop, now), (Tick::Passing, now)];
    let mut passing = Some(Passing { holder: 1, before: 2, known: vec![] });
    let (rename, toast3) = apply_launch_done(&mut st, &mut starting, &mut timers, &mut passing, broken_lnk.clone(), Some(real_exe.clone()), true, String::new());
    assert_eq!(rename, Some((broken_lnk, real_exe.clone())));
    assert_eq!(starting[0].0, real_exe);
    assert!(toast3.is_none());
    assert!(passing.is_some());
}

fn needs_all_screens(cfg: &Config) -> bool {
    cfg.fences.enabled || cfg.bar.follow_mouse || cfg.bar.all_screens || cfg.top_bar.enabled && cfg.top_bar.all_screens || cfg.widgets.items.iter().any(|w| w.enabled)
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}
