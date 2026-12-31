//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Convert,
    Video,
    Project(crate::project::Panel),
    RenameFence(usize),
    TopBar,
    TopIsland(smooth_core::config::IslandStyle),
    TopMenu,
    ConfirmUninstall,
    IslandMedia,
    Player {
        fullscreen: bool,
    },
    Island(Island),
    Home,
    Drawer,
    DrawerEdit(String, bool),
    LayoutEditor,
    PowerDialog(crate::energy::Dialog),
    Search,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    FenceTip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Players,
    Cloud,
    InstallCatalogApp(usize),
    Material,
    Layout,
    Bind(usize),
    Plans,
    Group(String),
    AppGroup(String),
    Bin,
    Music,
    Files,
    Transfer(usize, String),
    Fence(usize),
    FenceSort(usize),
    DesktopWidget(smooth_core::config::DesktopWidgetKind),
    App(String),
    DrawerApp(String),
    DrawerTile(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    Clash,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    TopBar,
    Player,
    Widgets,
    General,
    Look,
    Bar,
    Groups,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    Tools,
    Sync,
    About,
}
impl Page {
    pub const ALL: [Page; 17] = [
        Page::General,
        Page::Look,
        Page::Bar,
        Page::TopBar,
        Page::Player,
        Page::Widgets,
        Page::Groups,
        Page::Home,
        Page::Search,
        Page::Alerts,
        Page::Keys,
        Page::Ai,
        Page::Feeds,
        Page::Tools,
        Page::Sync,
        Page::Privacy,
        Page::About,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
    Calendar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    SyncPass,
    SyncRepo,
    SyncBranch,
    SyncPat,
    SyncTime,
    DrawerName,
    LayoutName,
    Keyword,
    TopmostKey,
    DesktopKey,
    FenceName,
    QishuiShare,
    CountdownTitle,
    CountdownDate,
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    CategoryNew,
    CategoryRename,
    CategoryAppFilter,
}
impl Field {
    pub fn masked(self, reveal_sync: bool) -> bool {
        self.secret() && !(self == Self::SyncPass && reveal_sync)
    }
    pub fn secret(self) -> bool {
        matches!(self, Self::WifiPassword | Self::SyncPass | Self::SyncPat)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    SelectCatalogApp(usize),
    InstallCatalogApp(usize),
    Organize(crate::drawer::Action),
    Arrange(crate::arrange::Action),
    Energy(crate::energy::Action),
    Music,
    Drawer,
    RestartDesk,
    EmptyBin,
    Console(crate::dock::Console),
    TimerView(bool),
    Stopwatch,
    ResetWatch,
    StartCountdown,
    DownloadWallpapers,
    Browse(crate::pick::Purpose),
    Convert(crate::convert::Target),
    Project(crate::project::Action),
    Arroxy,
    Sync(crate::sync::Command),
    AddFence,
    FencePage(usize, bool),
    FenceStow(usize),
    FenceStowAll(bool),
    FenceStackSide(usize, smooth_core::config::FenceStackSide),
    FenceOrganize,
    FenceUndoOrganize,
    FenceSort(usize, smooth_core::config::FenceSort),
    FenceOpenFolder(usize),
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    Uninstall(String),
    ToggleUninstallData,
    ConfirmRemoval,
    Files,
    TaskManager,
    DiskAnalyzer,
    DiskCleaner,
    PhotoViewer,
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32, String),
    Window(isize),
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    Edit(String),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u64),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u64),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Workbench(String),
    CareyClash,
    RefreshHub,
    OpenCareyDockInT3,
    DispatchTask(String, String),
    OpenMediaFeature(usize),
    OpenMediaArticle(u64, String),
    CatSelect(usize),
    CatAdd,
    CatRename(usize),
    CatDelete(usize),
    CatMove(usize, i32),
    CatToggle(usize),
    CatAppAdd(usize, String),
    CatAppRemove(usize, String),
    CatAppMove(usize, String, i32),
    CatResetDefaults,
    RefreshFolders,
    ImeToggleCnEn,
    ImeToggleShape,
    ImeTogglePunct,
    ImeToggleCaps,
    ImeSwitchLayout,
    ReturnDesktop,
    ToggleShowDesktop,
    LyricsOffset(i32),
    ReloadLyrics,
    ImportQishuiShare,
    ImportLrc,
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Output(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| {
            // Our public tag may differ from Cargo's version (1.01 vs 1.0.1).
            // A genuine three-part release such as v1.1.0 is still an upgrade.
            let tag = r.url.rsplit('/').nth(1).unwrap_or_default().trim_start_matches('v');
            r.version > Version::own() && tag != smooth_core::DISPLAY_VERSION
        })
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Code,
    Timer,
    Next(usize),
    Idle,
}

pub struct State {
    pub drawer: crate::drawer::Drawer,
    pub greeting_since: Option<Instant>,
    pub arrangement: crate::arrange::Session,
    pub badges: crate::badges::Read,
    pub energy: crate::energy::Energy,
    pub ring: crate::convert::Ring,
    pub folders: HashMap<String, Vec<String>>,
    pub fence_dirs: HashMap<String, bool>,
    pub fence_meta: HashMap<String, crate::fences::FenceEntryMeta>,
    pub fence_undo_available: bool,
    pub sync: crate::sync::Panel,
    pub video_progress: Option<u8>,
    pub downloading_argus: bool,
    pub mouse_screen: isize,
    pub fence_pages: HashMap<usize, usize>,
    pub cfg: Config,
    pub files_available: bool,
    pub photo_available: bool,
    pub uninstall_data: bool,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub picker: crate::app_picker::Library,
    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub jelly: crate::jelly::Cache,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub vinyl: crate::views::player::Vinyl,
    pub countdown_error: Option<&'static str>,
    pub lyrics: Option<smooth_core::lyrics::SyncedLyrics>,
    pub lyrics_key: String,
    pub lyrics_loading: bool,
    pub lyrics_notice: Option<String>,
    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub pack_status: &'static str,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub dock_paused: bool,
    pub bin: crate::dock::Bin,
    pub timer_view: Option<bool>,
    pub stopwatch: Option<std::time::Instant>,
    pub elapsed: std::time::Duration,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    pub ai_folders: Vec<crate::careydesk::AiFolder>,
    pub ai_projects: Vec<os::agents::ProjectThreads>,
    pub hub: crate::careydesk::HubSnapshot,
    pub hub_msg: String,
    pub cat_selected: usize,
    pub ime: crate::careydesk::ImeStatus,
    pub desktop: crate::desktop::Desktop,
}

impl State {
    pub fn new(mut cfg: Config, look: os::util::SystemLook) -> State {
        crate::drawer::register_groups(&mut cfg.bar);
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            ring: Default::default(),
            folders: Default::default(),
            fence_dirs: Default::default(),
            fence_meta: Default::default(),
            fence_undo_available: false,
            sync: Default::default(),
            video_progress: None,
            downloading_argus: false,
            mouse_screen: 0,
            fence_pages: Default::default(),
            pal: Palette::with_preset(true, accent, cfg.look.tint, cfg.look.preset),
            cfg,
            files_available: os::tools::tool_path("CareyFiles.exe").is_some(),
            photo_available: os::tools::tool_path("CareyPhoto.exe").is_some(),
            uninstall_data: false,
            look,
            accent,
            now,
            user: String::new(),
            picker: Default::default(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            jelly: Default::default(),
            icons: Default::default(),
            wanted: Default::default(),
            vinyl: Default::default(),
            countdown_error: None,
            drawer: Default::default(),
            greeting_since: None,
            arrangement: Default::default(),
            badges: Default::default(),
            energy: Default::default(),
            lyrics: None,
            lyrics_key: String::new(),
            lyrics_loading: false,
            lyrics_notice: None,
            track: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            code: None,
            volume_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            pack_status: "按需安装，已安装的资源包随版本更新",
            wallpapers: vec![],
            recent: vec![],
            dock_paused: false,
            bin: Default::default(),
            timer_view: None,
            stopwatch: None,
            elapsed: Default::default(),
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
            ai_folders: vec![],
            ai_projects: vec![],
            hub: crate::careydesk::HubSnapshot::default(),
            hub_msg: String::new(),
            cat_selected: 0,
            ime: crate::careydesk::ImeStatus::default(),
            desktop: Default::default(),
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        if n.is_t3() {
            if let Some(app) = self.t3() {
                return app.id.clone();
            }
        }
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        if let Some(a) = self
            .apps
            .iter()
            .find(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(id) && !crate::careydesk::is_electron_wrapper(&a.name, &a.target))
        {
            return a.name.clone();
        }
        if let Some(t) = self.cfg.bar.pin_targets.get(id).filter(|t| !t.name.is_empty()) {
            return t.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn icon_key<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(custom) = self.cfg.bar.icons.get(id) {
            return custom.as_str();
        }
        if let Some(target) = self.cfg.bar.pin_targets.get(id) {
            if !target.exe.is_empty() && !std::path::Path::new(id).exists() {
                return target.exe.as_str();
            }
        }
        id
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    pub fn minimal(&self, monitor: isize) -> bool {
        self.main != 0 && monitor != self.main && self.cfg.bar.all_screens && !self.cfg.bar.secondary_full
    }
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        self.minimal(monitor) || b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if !self.minimal(monitor) && (own.is_empty() || !self.own_only(monitor)) {
            all
        } else {
            own
        }
    }
    /// Timeline, cover and pause events for the same song must not restart a search.
    pub fn begin_lyrics(&mut self, force: bool) -> Option<smooth_core::lyrics::TrackQuery> {
        let query = self.track.as_ref().filter(|_| self.cfg.lyrics.enabled).map(os::media::Track::lyrics_query).filter(|q| !q.title.is_empty());
        let key = query.as_ref().map_or("", |q| q.cache_key.as_str());
        if key == self.lyrics_key && (!force || self.lyrics_loading) {
            return None;
        }
        self.lyrics_key = key.to_owned();
        self.lyrics = None;
        self.lyrics_notice = None;
        self.lyrics_loading = query.is_some();
        query
    }

    /// A late result cannot clear the next song's loading indicator.
    pub fn finish_lyrics(&mut self, key: &str) -> bool {
        if !self.lyrics_loading || key != self.lyrics_key {
            return false;
        }
        self.lyrics_loading = false;
        true
    }

    pub fn current_lyrics_offset(&self) -> i32 {
        let cfg = &self.cfg.lyrics;
        cfg.default_offset_ms.saturating_add(cfg.track_offsets.get(&self.lyrics_key).copied().unwrap_or_default())
    }

    pub fn lyric_index(&self) -> Option<usize> {
        let ms = (self.track.as_ref()?.now() * 1000.0) as i64;
        self.lyrics.as_ref()?.active_index(ms, self.current_lyrics_offset())
    }

    pub fn current_lyric_line(&self) -> Option<&smooth_core::lyrics::LyricLine> {
        self.lyrics.as_ref()?.lines.get(self.lyric_index()?)
    }

    /// Schedule from the last painted line, so a boundary crossed during paint wakes us immediately.
    pub fn next_lyric_delay(&self, painted: Option<usize>) -> Option<u64> {
        let track = self.track.as_ref().filter(|t| t.playing)?;
        let next = self.lyrics.as_ref()?.lines.get(painted.map_or(0, |i| i + 1))?;
        let at = next.time_ms.saturating_sub(i64::from(self.current_lyrics_offset()));
        if track.duration > 0.0 && at > (track.duration * 1000.0) as i64 {
            return None;
        }
        Some(((at as f64 - track.now() * 1000.) / track.rate).ceil().clamp(1., 86_400_000.) as u64)
    }

    pub fn pill(&self) -> Pill {
        if self.cfg.alerts_in_top_island() {
            return Pill::Idle;
        }
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed (skip bare Electron wrappers).
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| {
            !a.name.trim().eq_ignore_ascii_case("electron") && !a.target.to_lowercase().ends_with("\\electron.exe") && (a.name.starts_with("T3 Code") || a.name.trim().eq_ignore_ascii_case("t3"))
        })
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_clock_stops_when_paused_or_out_of_lines() {
        let mut st = crate::render::demo(true, None, None);
        let track = st.track.as_mut().unwrap();
        track.playing = true;
        track.position = 0.0;
        track.at = Instant::now();
        let line = smooth_core::lyrics::LyricLine { time_ms: 30_000, text: "test".into(), translation: None };
        st.lyrics = Some(smooth_core::lyrics::SyncedLyrics { source: smooth_core::config::LyricsSource::Lrclib, title: String::new(), artist: String::new(), instrumental: false, lines: vec![line] });
        assert!(matches!(st.next_lyric_delay(None), Some(1..=30_000)));
        assert_eq!(st.next_lyric_delay(Some(0)), None);
        st.cfg.lyrics.default_offset_ms = 31_000;
        assert_eq!(st.next_lyric_delay(None), Some(1));
        st.track.as_mut().unwrap().playing = false;
        assert_eq!(st.next_lyric_delay(None), None);
        st.track.as_mut().unwrap().playing = true;
        st.lyrics.as_mut().unwrap().lines.clear();
        assert_eq!(st.next_lyric_delay(None), None);
    }

    #[test]
    fn default_dock_owns_notifications_codes_timers_and_agent_questions() {
        let mut st = crate::render::demo(true, None, None);
        st.events.clear();
        let until = Instant::now() + Duration::from_secs(60);
        st.agents = Some(vec![Agent { id: "t3".into(), title: "Test".into(), project: String::new(), run: String::new(), phase: Phase::Question }]);
        st.timer = Some(Timer { total: 60, ends: until, paused: None, focus: false });
        st.toast = Some(Toast { note: st.notes[0].clone(), until, to: To::Sender });
        assert!(!st.cfg.alerts_in_top_island());
        assert_eq!(st.pill(), Pill::Toast);
        st.toast = None;
        assert_eq!(st.pill(), Pill::Code);
        st.code = None;
        assert_eq!(st.pill(), Pill::Timer);
        st.timer = None;
        assert_eq!(st.pill(), Pill::Agents);
    }

    #[test]
    fn alerts_follow_the_selected_location() {
        let mut st = crate::render::demo(true, None, None);
        let until = Instant::now() + Duration::from_secs(60);
        st.timer = Some(Timer { total: 60, ends: until, paused: None, focus: false });
        st.toast = Some(Toast { note: st.notes[0].clone(), until, to: To::Sender });
        st.cfg.top_bar.enabled = true;
        for enabled in [false, true] {
            st.cfg.top_bar.island_enabled = enabled;
            assert_eq!(st.pill(), if enabled { Pill::Idle } else { Pill::Toast });
        }
        st.toast = None;
        assert_eq!(st.pill(), Pill::Idle);
        st.cfg.top_bar.island_enabled = false;
        assert_eq!(st.pill(), Pill::Code);
        st.code = None;
        assert_eq!(st.pill(), Pill::Timer);
        st.cfg.top_bar.island_enabled = true;
        assert_eq!(st.pill(), Pill::Idle);
    }

    #[test]
    fn lyrics_follow_the_song_not_the_transport() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        st.track = Some(os::media::Track {
            rate: 1.,
            stopped: false,
            app: "Music".into(),
            title: "First".into(),
            artist: "Band".into(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 120.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 1,
        });
        let first = st.begin_lyrics(false).unwrap();
        st.track.as_mut().unwrap().playing = false;
        assert!(st.begin_lyrics(false).is_none());
        st.track.as_mut().unwrap().title = "Second".into();
        let second = st.begin_lyrics(false).unwrap();
        assert!(!st.finish_lyrics(&first.cache_key));
        assert!(st.lyrics_loading && st.finish_lyrics(&second.cache_key));
        assert!(st.begin_lyrics(false).is_none());
        assert_eq!(st.begin_lyrics(true), Some(second.clone()));
        st.cfg.lyrics.enabled = false;
        assert!(st.begin_lyrics(true).is_none());
        assert!(!st.finish_lyrics(&second.cache_key));
        assert!(st.lyrics_key.is_empty() && !st.lyrics_loading);
    }

    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!(shown(&st, 2), "a1");
        assert!(windows(&st, "b", 2).is_empty());
        st.cfg.bar.secondary_full = true;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
}
