//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
pub use crate::color::GlassPreset;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(MaterialTheme { MatteObsidian, PorcelainWhite, TranslucentFrost });
choice!(WallpaperMode { FollowMaterial, BlackGold, WhiteGold, Shadow, Off });
choice!(CursorMode { FollowMaterial, BlackGold, WhiteGold, Frost, Off });
choice!(TrailStrength { Standard, Subtle });
choice!(IconStyle { Tactile3D, Jelly3D, Classic });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MaterialMode {
    #[default]
    FollowSystem,
    Manual(MaterialTheme),
}

impl MaterialMode {
    pub fn resolve(self, dark: bool, prefer_frost: bool) -> MaterialTheme {
        match self {
            Self::Manual(theme) => theme,
            Self::FollowSystem if !dark => MaterialTheme::PorcelainWhite,
            Self::FollowSystem if prefer_frost => MaterialTheme::TranslucentFrost,
            Self::FollowSystem => MaterialTheme::MatteObsidian,
        }
    }
}

// Upgrade the previous default, but respect an explicit opt-out of sculpted icons.
fn read_icon_style<'de, D: serde::Deserializer<'de>>(d: D) -> Result<IconStyle, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Style(IconStyle),
        Legacy(bool),
    }
    Ok(match Stored::deserialize(d)? {
        Stored::Style(style) => style,
        Stored::Legacy(true) => IconStyle::Tactile3D,
        Stored::Legacy(false) => IconStyle::Classic,
    })
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(IslandStyle { Floating, Notch });
choice!(LyricsSource { Qishui, Netease, QqMusic, Kugou, Lrclib });
choice!(DesktopWidgetKind { Clock, Weather, PerfRings, Music, Calendar, Todo, Countdown });
choice!(WidgetSize { Small, Medium, Large });

fn enabled() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarCfg {
    #[serde(default)]
    pub enabled: bool,
    // Absent on profiles saved before 2.1.1. New profiles already use the new default.
    #[serde(default)]
    pub v211_topbar_default_off: bool,
    #[serde(default)]
    pub all_screens: bool,
    #[serde(default)]
    pub reserve_space: bool,
    #[serde(default = "enabled")]
    pub hide_in_fullscreen: bool,
    #[serde(default = "enabled")]
    pub island_enabled: bool,
    #[serde(default)]
    pub island_style: IslandStyle,
    #[serde(default = "enabled")]
    pub island_lyrics: bool,
    #[serde(default = "enabled")]
    pub privacy_dots: bool,
    #[serde(default = "enabled")]
    pub show_search: bool,
    #[serde(default = "enabled")]
    pub show_desktop_corner: bool,
    #[serde(default = "enabled")]
    pub auto_dedup_bottom_status: bool,
    #[serde(default = "enabled")]
    pub route_alerts_to_island: bool,
}

impl Default for TopBarCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            v211_topbar_default_off: true,
            all_screens: false,
            reserve_space: false,
            hide_in_fullscreen: true,
            island_enabled: true,
            island_style: IslandStyle::Floating,
            island_lyrics: true,
            privacy_dots: true,
            show_search: true,
            show_desktop_corner: true,
            auto_dedup_bottom_status: true,
            route_alerts_to_island: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsCfg {
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default = "enabled")]
    pub bilingual: bool,
    #[serde(default = "enabled")]
    pub vinyl_style: bool,
    #[serde(default = "LyricsCfg::sources")]
    pub sources: Vec<LyricsSource>,
    #[serde(default)]
    pub default_offset_ms: i32,
    /// Indexed by TrackQuery::cache_key. Positive offsets advance the lyrics.
    #[serde(default)]
    pub track_offsets: BTreeMap<String, i32>,
}

impl LyricsCfg {
    pub fn move_source(&mut self, index: usize, up: bool) {
        let target = if up { index.checked_sub(1) } else { index.checked_add(1) };
        if let Some(target) = target.filter(|&i| i < self.sources.len() && index < self.sources.len()) {
            self.sources.swap(index, target);
        }
    }
    fn sources() -> Vec<LyricsSource> {
        LyricsSource::ALL.to_vec()
    }
}

impl Default for LyricsCfg {
    fn default() -> Self {
        Self { enabled: true, bilingual: true, vinyl_style: true, sources: Self::sources(), default_offset_ms: 0, track_offsets: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopWidgetPlacement {
    #[serde(default)]
    pub kind: DesktopWidgetKind,
    /// Distinguishes a drag to (0, 0) from an unplaced default.
    #[serde(default)]
    pub placed: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub size: WidgetSize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CountdownItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// Local calendar date in YYYY-MM-DD format.
    #[serde(default)]
    pub target_date: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsCfg {
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "WidgetsCfg::placements")]
    pub items: Vec<DesktopWidgetPlacement>,
    #[serde(default)]
    pub countdowns: Vec<CountdownItem>,
    #[serde(default)]
    pub clock_analog: bool,
}

impl WidgetsCfg {
    fn placements() -> Vec<DesktopWidgetPlacement> {
        DesktopWidgetKind::ALL.iter().map(|&kind| DesktopWidgetPlacement { kind, ..Default::default() }).collect()
    }
}

impl Default for WidgetsCfg {
    fn default() -> Self {
        Self { locked: false, items: Self::placements(), countdowns: Vec::new(), clock_analog: false }
    }
}

choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, Zh, En, Pl });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    DeskAi,
    DeskWork,
    DeskChat,
    DeskWeb,
    DeskCloud,
    DeskMedia,
    DeskGames,
    DeskCustom1,
    DeskCustom2,
    DeskCustom3,
    DeskCustom4,
    DeskFolders,
    DeskIme,
    DeskHome,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::DeskAi,
        Island::DeskWork,
        Island::DeskChat,
        Island::DeskWeb,
        Island::DeskCloud,
        Island::DeskMedia,
        Island::DeskGames,
        Island::DeskCustom1,
        Island::DeskCustom2,
        Island::DeskCustom3,
        Island::DeskCustom4,
        Island::DeskFolders,
        Island::DeskIme,
        Island::DeskHome,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
    pub fn is_desk_group(self) -> bool {
        matches!(
            self,
            Island::DeskAi
                | Island::DeskWork
                | Island::DeskChat
                | Island::DeskWeb
                | Island::DeskCloud
                | Island::DeskMedia
                | Island::DeskGames
                | Island::DeskCustom1
                | Island::DeskCustom2
                | Island::DeskCustom3
                | Island::DeskCustom4
        )
    }
    pub fn is_user_category(self) -> bool {
        matches!(
            self,
            Island::DeskGames
                | Island::DeskMedia
                | Island::DeskWeb
                | Island::DeskCloud
                | Island::DeskChat
                | Island::DeskAi
                | Island::DeskCustom1
                | Island::DeskCustom2
                | Island::DeskCustom3
                | Island::DeskCustom4
        )
    }
    pub fn is_icon_island(self) -> bool {
        self == Island::Apps || self.is_desk_group()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    pub player: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub music: Music,
    pub general: General,
    pub look: Look,
    #[serde(default)]
    pub tools: ToolsCfg,
    pub bar: Bar,
    #[serde(default)]
    pub top_bar: TopBarCfg,
    #[serde(default)]
    pub lyrics: LyricsCfg,
    #[serde(default)]
    pub widgets: WidgetsCfg,
    #[serde(default)]
    pub fences: FencesCfg,
    pub topology: String,
    pub profiles: BTreeMap<String, DisplayProfile>,
    #[serde(default)]
    pub converter: ConverterCfg,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsCfg {
    pub use_carey_files: bool,
    pub enable_task_manager: bool,
    pub use_argus: bool,
    pub enable_disk_tools: bool,
    pub photo_viewer_default: bool,
}

impl Default for ToolsCfg {
    fn default() -> Self {
        Self { use_carey_files: true, photo_viewer_default: true, enable_task_manager: true, use_argus: false, enable_disk_tools: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub music_player: String,
    pub desktop_enabled: bool,
    pub desktop_key: String,
    pub topmost_enabled: bool,
    pub topmost_key: String,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    #[serde(default)]
    pub preset: GlassPreset,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomCategory {
    pub slot: Island,
    pub name: String,
    pub enabled: bool,
    /// When false, built-in categories use CareyDesk's smart auto-detection; once user adds/removes apps,
    /// `customized` becomes true and renders the user's exact `apps` list.
    pub customized: bool,
    pub apps: Vec<String>,
}

impl Default for CustomCategory {
    fn default() -> Self {
        Self { slot: Island::DeskCustom1, name: "新分类".into(), enabled: true, customized: true, apps: vec![] }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchTarget {
    pub exe: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub workdir: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub monitor_policies: BTreeMap<String, DockPolicy>,
    pub secondary_full: bool,
    pub screen_plans: BTreeMap<String, String>,
    pub desktop_scope: DesktopScope,
    pub wallpaper_fit: WallpaperFit,
    pub follow_mouse: bool,
    pub hide_in_fullscreen: bool,
    pub drawer_columns: usize,
    #[serde(alias = "jelly_icons", deserialize_with = "read_icon_style")]
    pub icon_style: IconStyle,
    pub material_mode: MaterialMode,
    pub wallpaper: WallpaperMode,
    pub wallpaper_video: bool,
    pub gaze: bool,
    pub cursor: CursorMode,
    pub cursor_trail: bool,
    pub trail_strength: TrailStrength,
    pub prefer_frost: bool,
    pub group_apps: bool,
    /// Within-category drag order, independent of pin state.
    pub app_order: Vec<String>,
    #[serde(alias = "category_overrides")]
    pub drawer_groups: BTreeMap<String, String>,
    pub drawer_names: BTreeMap<String, String>,
    pub drawer_hidden: Vec<String>,
    pub muted_badge_apps: Vec<String>,
    pub layouts: BTreeMap<String, Vec<LayoutCell>>,
    pub current_layout: String,
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    /// Machine-local durable launch targets for parameterized or script-host shortcuts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_targets: BTreeMap<String, LaunchTarget>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    #[serde(alias = "start_pins")]
    pub drawer_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
    /// User-manageable icon categories (edited in Settings -> 分类与图标, locked on bar to prevent mis-touches).
    pub categories: Vec<CustomCategory>,
}

impl Bar {
    pub const DEFAULT_GROUPS: [(Island, &'static str); 8] = [
        (Island::DeskGames, "游戏"),
        (Island::DeskMedia, "视频与音乐"),
        (Island::DeskWeb, "浏览器"),
        (Island::DeskCloud, "网盘"),
        (Island::DeskChat, "聊天"),
        (Island::DeskAi, "AI 软件"),
        (Island::DeskWork, "Carey 与工具"),
        (Island::Apps, "其他应用"),
    ];
    pub fn default_categories() -> Vec<CustomCategory> {
        Self::DEFAULT_GROUPS.into_iter().map(|(slot, name)| CustomCategory { slot, name: name.into(), enabled: true, customized: false, apps: vec![] }).collect()
    }
    pub fn next_free_custom_slot(&self) -> Option<Island> {
        [Island::DeskCustom1, Island::DeskCustom2, Island::DeskCustom3, Island::DeskCustom4, Island::DeskGames, Island::DeskMedia, Island::DeskWeb, Island::DeskCloud, Island::DeskChat, Island::DeskAi]
            .into_iter()
            .find(|s| !self.categories.iter().any(|c| c.slot == *s))
    }
    pub fn sync_category_order(&mut self) {
        // Keep user categories grouped right after Pill in their exact `categories` sequence
        let mut rest: Vec<Island> = self.order.iter().copied().filter(|i| !i.is_user_category() && !matches!(i, Island::DeskWork | Island::Apps)).collect();
        let insert_at = rest.iter().position(|i| *i == Island::Pill).map(|p| p + 1).unwrap_or(0);
        let cats: Vec<Island> = self.categories.iter().filter(|c| c.enabled).map(|c| c.slot).collect();
        for (offset, slot) in cats.into_iter().enumerate() {
            rest.insert(insert_at + offset, slot);
        }
        self.order = rest;
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else if !crate::dedicated::managed_tray(key) {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }

    /// Atomically replace an app/shortcut ID across every bar collection without losing order, grouping, or custom icon.
    pub fn rename_app_id(&mut self, old: &str, new: &str) -> bool {
        if old.is_empty() || new.is_empty() || old == new {
            return false;
        }
        let same = |a: &str, b: &str| {
            if b.contains(":\\") || b.starts_with("\\\\") {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        let replace_vec = |vec: &mut Vec<String>| -> bool {
            if !vec.iter().any(|item| same(item, old)) {
                return false;
            }
            let mut has_new = vec.iter().any(|item| same(item, new));
            let mut next = Vec::with_capacity(vec.len());
            for item in vec.drain(..) {
                if same(&item, old) {
                    if !has_new {
                        next.push(new.to_string());
                        has_new = true;
                    }
                } else {
                    next.push(item);
                }
            }
            *vec = next;
            true
        };
        fn replace_map<V>(map: &mut BTreeMap<String, V>, old: &str, new: &str, same: impl Fn(&str, &str) -> bool) -> bool {
            let Some(key) = map.keys().find(|k| same(k, old)).cloned() else {
                return false;
            };
            if let Some(val) = map.remove(&key) {
                if !map.keys().any(|k| same(k, new)) {
                    map.insert(new.to_string(), val);
                }
            }
            true
        }
        let mut changed = false;
        if let Some(pins) = &mut self.pins {
            changed |= replace_vec(pins);
        }
        if let Some(drawer_pins) = &mut self.drawer_pins {
            changed |= replace_vec(drawer_pins);
        }
        for cat in &mut self.categories {
            changed |= replace_vec(&mut cat.apps);
        }
        changed |= replace_vec(&mut self.app_order);
        changed |= replace_vec(&mut self.hidden_apps);
        changed |= replace_vec(&mut self.drawer_hidden);
        changed |= replace_vec(&mut self.muted_badge_apps);
        changed |= replace_map(&mut self.drawer_groups, old, new, same);
        changed |= replace_map(&mut self.drawer_names, old, new, same);
        changed |= replace_map(&mut self.icons, old, new, same);
        changed |= replace_map(&mut self.pin_targets, old, new, same);
        for cells in self.layouts.values_mut() {
            for cell in cells {
                if same(&cell.id, old) {
                    cell.id = new.to_string();
                    changed = true;
                }
            }
        }
        changed
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FenceSort {
    #[default]
    Name,
    Modified,
    Kind,
}

choice!(FenceStackSide { Left, Right });

/// Per-monitor overall stow stack state (accordion stack docked to Left or Right edge).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FenceMonitorStack {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub side: FenceStackSide,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_id: Option<String>,
    /// Stable display order of zone IDs belonging to this monitor's stack.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopFenceZone {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub folder_path: Option<String>,
    #[serde(default)]
    pub storage_root: Option<std::path::PathBuf>,
    #[serde(default)]
    pub desktop_link: Option<std::path::PathBuf>,
    #[serde(default)]
    pub excluded: Vec<String>,
    /// Project shortcuts, independent of the legacy single-directory drop target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folder_paths: Vec<String>,
    /// Labels only. All operations still use the original entry paths.
    #[serde(default)]
    pub display_names: BTreeMap<String, String>,
    #[serde(default)]
    pub placed: bool,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default = "zone_width")]
    pub width: f32,
    #[serde(default = "zone_height")]
    pub height: f32,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub sort: FenceSort,
    #[serde(default = "zone_icon_size")]
    pub icon_size: u16,
    /// Virtual shortcuts, preserved when temporarily bound to a directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<String>,
    /// Suggestions only. Loading a zone never moves files.
    #[serde(default)]
    pub rules: Vec<String>,
    /// Original expanded `[x, y, width, height]` before entering the dock stack
    /// (`x, y` in physical pixels, `width, height` in DIPs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_home: Option<[i32; 4]>,
}

fn zone_width() -> f32 {
    320.0
}
fn zone_height() -> f32 {
    240.0
}
fn zone_icon_size() -> u16 {
    32
}

impl Default for DesktopFenceZone {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            folder_path: None,
            storage_root: None,
            desktop_link: None,
            excluded: vec![],
            folder_paths: vec![],
            display_names: BTreeMap::new(),
            placed: false,
            x: 0.0,
            y: 0.0,
            width: zone_width(),
            height: zone_height(),
            collapsed: false,
            locked: false,
            sort: FenceSort::default(),
            icon_size: zone_icon_size(),
            entries: vec![],
            rules: vec![],
            stack_home: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FencesCfg {
    pub default_project_fence_root: Option<std::path::PathBuf>,
    pub desktop_links: bool,
    pub dedup_desktop: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub zones: Vec<DesktopFenceZone>,
    #[serde(default)]
    pub double_click_desktop_hide: bool,
    #[serde(default)]
    pub stack_side: FenceStackSide,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub monitor_stacks: BTreeMap<String, FenceMonitorStack>,
}

impl DesktopFenceZone {
    pub fn root(&self) -> Option<&str> {
        self.storage_root.as_ref().and_then(|p| p.to_str()).or(self.folder_path.as_deref())
    }
    pub fn bind_folder(&mut self, path: String) -> bool {
        if path.trim().is_empty() || self.folder_paths.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
            return false;
        }
        self.folder_paths.push(path);
        true
    }
}

impl FencesCfg {
    /// Transfer the binding only. Validate both zones before changing either.
    pub fn transfer_folder(&mut self, from: &str, to: &str, path: &str) -> bool {
        if from == to || from.is_empty() || to.is_empty() {
            return false;
        }
        let Some(src) = self.zones.iter().position(|z| z.id == from) else { return false };
        let Some(dst) = self.zones.iter().position(|z| z.id == to) else { return false };
        let Some(index) = self.zones[src].folder_paths.iter().position(|p| p.eq_ignore_ascii_case(path)) else { return false };
        let path = self.zones[src].folder_paths[index].clone();
        if !self.zones[dst].bind_folder(path) {
            return false;
        }
        let path = self.zones[src].folder_paths.remove(index);
        if let Some(label) = self.zones[src].display_names.remove(&path) {
            self.zones[dst].display_names.insert(path, label);
        }
        true
    }
}

#[test]
fn transfer_is_atomic_and_keeps_legacy_directory() {
    let mut f: FencesCfg = serde_json::from_str(r#"{"zones":[{"id":"a","folder_path":"legacy"},{"id":"b"}]}"#).unwrap();
    assert!(f.zones[0].bind_folder("docs".into()));
    assert!(f.zones[0].bind_folder("other".into()));
    f.zones[0].display_names.insert("docs".into(), "Documents".into());
    assert!(!f.transfer_folder("a", "missing", "docs"));
    assert!(f.transfer_folder("a", "b", "DOCS"));
    assert_eq!(f.zones[0].folder_path.as_deref(), Some("legacy"));
    assert_eq!(f.zones[0].folder_paths, ["other"]);
    assert_eq!(f.zones[1].folder_paths, ["docs"]);
    assert!(f.zones[0].display_names.is_empty());
    assert_eq!(f.zones[1].display_names["docs"], "Documents");
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputMode {
    #[default]
    SameDirectory,
    Directory(String),
}

impl OutputMode {
    pub fn output_dir(&self) -> Option<&Path> {
        match self {
            Self::SameDirectory => None,
            Self::Directory(dir) => Some(Path::new(dir)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConverterCfg {
    #[serde(default = "enabled")]
    pub ring_enabled: bool,
    #[serde(default)]
    pub output_mode: OutputMode,
}

impl Default for ConverterCfg {
    fn default() -> Self {
        Self { ring_enabled: true, output_mode: OutputMode::default() }
    }
}

fn double_ctrl_ms() -> u32 {
    350
}

fn doc_search_roots() -> Vec<String> {
    [dirs::desktop_dir(), dirs::document_dir()].into_iter().flatten().map(|path| path.to_string_lossy().into_owned()).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in the drawer; without it the search still finds them.
    pub all_apps: bool,
    #[serde(default = "enabled")]
    pub double_ctrl_enabled: bool,
    #[serde(default = "double_ctrl_ms")]
    pub double_ctrl_ms: u32,
    #[serde(default = "enabled")]
    pub pinyin_search_enabled: bool,
    #[serde(default = "enabled")]
    pub doc_content_search_enabled: bool,
    #[serde(default = "doc_search_roots")]
    pub doc_search_roots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            music_player: String::new(),
            desktop_enabled: true,
            desktop_key: "Alt + `".into(),
            topmost_enabled: true,
            topmost_key: "Alt + T".into(),
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: true,
            updates: false,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            preset: GlassPreset::Classic,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutCell {
    pub bounds: [f64; 4],
    pub id: String,
    pub exe: String,
    pub title: String,
    pub launch: bool,
}

impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            monitor_policies: BTreeMap::new(),
            secondary_full: false,
            screen_plans: Default::default(),
            desktop_scope: DesktopScope::ActiveMonitor,
            wallpaper_fit: WallpaperFit::SmartUltrawide,
            edge: Edge::Bottom,
            order: vec![Pill, DeskGames, DeskMedia, DeskWeb, DeskCloud, DeskChat, DeskAi, DeskWork, Apps, Tray, Status, DeskHome],
            all_screens: true,
            follow_mouse: false,
            hide_in_fullscreen: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            pin_targets: BTreeMap::new(),
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            drawer_pins: None,
            drawer_columns: 0,
            icon_style: IconStyle::default(),
            material_mode: MaterialMode::default(),
            wallpaper: WallpaperMode::default(),
            wallpaper_video: true,
            gaze: true,
            cursor: CursorMode::default(),
            cursor_trail: true,
            trail_strength: TrailStrength::default(),
            prefer_frost: false,
            group_apps: true,
            app_order: vec![],
            drawer_groups: Default::default(),
            drawer_names: Default::default(),
            drawer_hidden: vec![],
            muted_badge_apps: vec![],
            layouts: Default::default(),
            current_layout: "默认".into(),
            tray_pins: vec![],
            categories: Bar::default_categories(),
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self {
            engine: Engine::Google,
            files: true,
            recent: true,
            all_apps: true,
            double_ctrl_enabled: true,
            double_ctrl_ms: double_ctrl_ms(),
            pinyin_search_enabled: true,
            doc_content_search_enabled: true,
            doc_search_roots: doc_search_roots(),
        }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    pub fn show_home_media(&self) -> bool {
        self.home.media && !(self.top_bar.enabled && self.top_bar.island_enabled)
    }

    pub fn bottom_status_deduped(&self) -> bool {
        self.top_bar.enabled && self.top_bar.island_enabled && self.top_bar.auto_dedup_bottom_status
    }

    pub fn alerts_in_top_island(&self) -> bool {
        self.top_bar.enabled && self.top_bar.island_enabled && self.top_bar.route_alerts_to_island
    }

    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        Self::decode(text, None).unwrap_or_default()
    }

    fn decode(text: &str, migrate_to: Option<&Path>) -> Option<Self> {
        if text.trim_start().starts_with('{') {
            let mut config: Self = serde_json::from_str(text).ok()?;
            let legacy = !config.top_bar.v211_topbar_default_off;
            config.repair();
            if let Some(local) = migrate_to.filter(|_| legacy) {
                let _ = config.save(local);
            }
            return Some(config);
        }
        let mut t = text.parse::<toml::Table>().ok()?;
        if let Some(local) = migrate_to {
            Self::migrate_top_bar(&mut t, local);
        }
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            topology: section(&t, "topology"),
            profiles: section(&t, "profiles"),
            music: section(&t, "music"),
            general: section(&t, "general"),
            look: section(&t, "look"),
            tools: section(&t, "tools"),
            bar: section(&t, "bar"),
            top_bar: section(&t, "top_bar"),
            lyrics: section(&t, "lyrics"),
            widgets: section(&t, "widgets"),
            fences: section(&t, "fences"),
            converter: section(&t, "converter"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        c.repair();
        Some(c)
    }
    pub fn repair(&mut self) {
        if !self.top_bar.v211_topbar_default_off {
            self.top_bar.enabled = false;
            self.top_bar.v211_topbar_default_off = true;
        }
        // Migrate partial lists without losing existing priorities or placements.
        let mut seen = Vec::new();
        self.lyrics.sources.retain(|s| {
            if seen.contains(s) {
                false
            } else {
                seen.push(*s);
                true
            }
        });
        self.lyrics.sources.extend(LyricsSource::ALL.iter().filter(|s| !seen.contains(s)).copied());
        let mut kinds = Vec::new();
        self.widgets.items.retain(|w| {
            if kinds.contains(&w.kind) {
                false
            } else {
                kinds.push(w.kind);
                true
            }
        });
        self.widgets.items.extend(DesktopWidgetKind::ALL.iter().filter(|k| !kinds.contains(k)).map(|&kind| DesktopWidgetPlacement { kind, ..Default::default() }));
        // Migrate legacy v2.0-v2.3.0 flat bar or standalone IME/AI islands to v2.3.1 categorized glass boxes
        self.bar.order.retain(|i| !matches!(i, Island::DeskFolders | Island::DeskIme | Island::Ai));
        // CareyClash owns a dedicated status button beside Sound.
        self.bar.tray_pins.retain(|k| !k.to_lowercase().contains("careyclash") && !crate::dedicated::managed_tray(k));
        if let Some(ids) = &mut self.bar.pins {
            ids.retain(|id| crate::dedicated::identify(id).is_none());
        }
        if !self.bar.order.contains(&Island::DeskWork) || self.bar.order.starts_with(&[Island::Pill, Island::DeskAi, Island::DeskWork]) {
            let extras: Vec<Island> = self
                .bar
                .order
                .iter()
                .copied()
                .filter(|i| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network | Island::Github | Island::ScreenTime | Island::Wallpaper))
                .collect();
            let mut next = vec![Island::Pill, Island::DeskGames, Island::DeskMedia, Island::DeskWeb, Island::DeskCloud, Island::DeskChat, Island::DeskAi, Island::DeskWork, Island::Apps, Island::Tray];
            next.extend(extras);
            next.push(Island::Status);
            next.push(Island::DeskHome);
            self.bar.order = next;
        }
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, 0), (Island::Apps, usize::MAX), (Island::Status, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        // v1.01 stored the first six groups. Preserve any reordered, renamed or disabled slots.
        for cat in Bar::default_categories() {
            if !self.bar.categories.iter().any(|c| c.slot == cat.slot) {
                self.bar.categories.push(cat);
            }
        }
        if !self.bar.order.contains(&Island::DeskHome) {
            self.bar.order.push(Island::DeskHome);
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    // Update only the two affected keys. A roaming profile is imported into the local directory.
    fn migrate_top_bar(table: &mut toml::Table, local: &Path) {
        let Some(top) = table.entry("top_bar").or_insert_with(|| toml::Value::Table(Default::default())).as_table_mut() else { return };
        if top.get("v211_topbar_default_off").and_then(toml::Value::as_bool) == Some(true) {
            return;
        }
        top.insert("enabled".into(), false.into());
        top.insert("v211_topbar_default_off".into(), true.into());
        if let Ok(updated) = toml::to_string_pretty(table) {
            // A failed write is retried at next startup. The current session still uses the new default.
            let _ = crate::store::write_atomic(local, updated.as_bytes());
        }
    }

    pub fn load(path: &Path) -> Config {
        Self::read_profile(path, None)
    }

    pub fn readable(path: &Path) -> bool {
        crate::store::read(path).is_some_and(|s| Self::decode(&s, None).is_some())
    }

    /// Only the running shell persists the migration. Setup and trial runs remain read-only.
    pub fn load_at_startup(path: &Path, local: &Path) -> Config {
        Self::read_profile(path, Some(local))
    }

    fn read_profile(path: &Path, migrate_to: Option<&Path>) -> Config {
        let Some(text) = crate::store::read(path) else { return Config::default() };
        Self::decode(&text, migrate_to).unwrap_or_else(|| {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
            Config::default()
        })
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_policy_defaults_and_overrides() {
        let mut b = Bar::default();
        assert_eq!(b.policy("A", true), DockPolicy::AlwaysShow);
        assert_eq!(b.policy("B", false), DockPolicy::SmartFullscreenAutoHide);
        assert!(b.hidden_by_fullscreen("A", true));
        b.hide_in_fullscreen = false;
        assert!(!b.hidden_by_fullscreen("A", true) && b.hidden_by_fullscreen("B", false));
        b.monitor_policies.insert("secondary".into(), DockPolicy::Disabled);
        b.monitor_policies.insert("B".into(), DockPolicy::AlwaysShow);
        assert_eq!(b.policy("C", false), DockPolicy::Disabled);
        assert!(!b.hidden_by_fullscreen("B", false));
    }
    #[test]
    fn topology_switch_survives_toml_reload() {
        let mut c = Config::parse("[[fences.zones]]\nid='one'\nx=40.0\ny=48.0");
        c.select_display("1x_3840x2160".into());
        c.select_display("2x_5120x1440_3440x1440@-3440,0".into());
        c.fences.zones[0].x = -2540.;
        let mut d = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(d, c);
        d.select_display("1x_3840x2160".into());
        assert_eq!(d.fences.zones[0].x, 40.);
        d.select_display(c.topology.clone());
        assert_eq!(d.fences.zones[0].x, -2540.);
    }
    #[test]
    fn old_profiles_get_cursor_defaults_and_keep_opt_outs() {
        let mut bar: Bar = toml::from_str("follow_mouse = false").unwrap();
        assert!(bar.gaze && bar.cursor_trail && bar.cursor == CursorMode::FollowMaterial);
        bar.cursor = CursorMode::Off;
        bar.gaze = false;
        bar.cursor_trail = false;
        bar.trail_strength = TrailStrength::Subtle;
        let saved = toml::to_string(&bar).unwrap();
        assert_eq!(toml::from_str::<Bar>(&saved).unwrap(), bar);
    }
    #[test]
    fn removed_capture_setting_is_not_persisted_and_drawer_keeps_old_pins() {
        let config = Config::parse(r#"{"alerts":{"shots":true},"bar":{"start_pins":["notes"]}}"#);
        let data = serde_json::to_value(&config).unwrap();
        assert!(data["alerts"].get("shots").is_none());
        assert!(data["bar"].get("start_pins").is_none());
        assert_eq!(data["bar"]["drawer_pins"][0], "notes");
    }

    #[test]
    fn legacy_search_settings_keep_their_values_and_get_suite_defaults() {
        let legacy = r#"{"search":{"files":false,"recent":false,"all_apps":false},"tools":{"photo_viewer_default":false}}"#;
        let cfg: Config = serde_json::from_str(legacy).unwrap();
        assert_eq!(Config::parse(legacy), cfg);
        let dir = crate::test_dir("legacy-config");
        let path = dir.join("config.json");
        std::fs::write(&path, legacy).unwrap();
        assert_eq!(Config::load(&path), cfg);
        assert!(!path.with_extension("broken.toml").exists());
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(Config::parse("[search]\nfiles=false\nrecent=false\nall_apps=false\n[tools]\nphoto_viewer_default=false"), cfg);
        assert!(!cfg.search.files && !cfg.search.recent && !cfg.search.all_apps && !cfg.tools.photo_viewer_default);
        assert!(cfg.search.double_ctrl_enabled && cfg.search.pinyin_search_enabled && cfg.search.doc_content_search_enabled);
        assert_eq!(cfg.search.double_ctrl_ms, 350);
        assert_eq!(cfg.search.doc_search_roots, doc_search_roots());
        assert!(!cfg.fences.enabled && !cfg.fences.double_click_desktop_hide && cfg.fences.zones.is_empty());
        assert!(cfg.converter.ring_enabled && cfg.converter.output_mode.output_dir().is_none());
        let partial: Config = serde_json::from_str(r#"{"fences":{"zones":[{}]},"converter":{}}"#).unwrap();
        assert_eq!(partial.fences.zones, [DesktopFenceZone::default()]);
        assert_eq!(partial.converter, cfg.converter);
    }

    #[test]
    fn suite_settings_round_trip_in_json_and_toml() {
        let cfg = Config::parse(
            r#"{
            "fences":{"enabled":true,"double_click_desktop_hide":true,"zones":[
                {"id":"a","title":"文档","folder_path":"docs","x":-15,"y":22,"width":400,"height":300,
                 "locked":true,"collapsed":true,"icon_size":48,"rules":["*.pdf","年会"]},{"id":"b"}]},
            "search":{"double_ctrl_enabled":false,"double_ctrl_ms":420,"pinyin_search_enabled":false,
                      "doc_content_search_enabled":false,"doc_search_roots":[]},
            "converter":{"ring_enabled":false,"output_mode":{"directory":"out"}}
        }"#,
        );
        assert_eq!(cfg.fences.zones[0].rules, ["*.pdf", "年会"]);
        assert!(cfg.fences.zones[1].folder_path.is_none());
        assert!(cfg.search.doc_search_roots.is_empty());
        assert_eq!(cfg.converter.output_mode.output_dir(), Some(Path::new("out")));
        assert_eq!(Config::parse(&serde_json::to_string(&cfg).unwrap()), cfg);
        assert_eq!(Config::parse(&toml::to_string_pretty(&cfg).unwrap()), cfg);
    }

    #[test]
    fn photo_viewer_preference_survives_a_settings_save() {
        let defaults = Config::parse("").tools;
        assert!(defaults.use_carey_files && defaults.photo_viewer_default && defaults.enable_task_manager && defaults.enable_disk_tools);
        assert_eq!(Config::parse("[tools]\nphoto_viewer_default = false").tools, ToolsCfg { photo_viewer_default: false, ..defaults });
        let off = Config::parse("[tools]\nuse_carey_files=false\nenable_task_manager=false\nenable_disk_tools=false");
        assert!(!off.tools.use_carey_files && !off.tools.enable_task_manager && !off.tools.enable_disk_tools && off.tools.photo_viewer_default);
        assert_eq!(Config::parse(&toml::to_string(&off).unwrap()).tools, off.tools);
        let cfg = Config::parse("[tools]\nphoto_viewer_default = false");
        assert!(!cfg.tools.photo_viewer_default);
        assert!(!Config::parse(&toml::to_string_pretty(&cfg).unwrap()).tools.photo_viewer_default);
    }

    #[test]
    fn desktop_origin_and_top_bar_routing_survive_a_restart() {
        for (dedup, route) in [(false, true), (true, false), (false, false)] {
            let mut c = Config::default();
            c.top_bar.auto_dedup_bottom_status = dedup;
            c.top_bar.route_alerts_to_island = route;
            c.widgets.items[0].placed = true;
            c.widgets.items[0].enabled = true;
            c.widgets.items[1].x = -720.0;
            let restored = Config::parse(&toml::to_string_pretty(&c).unwrap());
            assert_eq!(restored.top_bar, c.top_bar);
            assert_eq!(restored.widgets, c.widgets);
        }
    }

    #[test]
    fn priority_boundaries_and_partial_config_roundtrip() {
        let mut c = Config::parse("[lyrics]\nsources=['kugou','kugou','qishui']");
        assert_eq!(c.lyrics.sources.len(), 5);
        c.lyrics.move_source(0, true);
        c.lyrics.move_source(4, false);
        c.lyrics.move_source(1, true);
        assert_eq!(c.lyrics.sources[..2], [LyricsSource::Qishui, LyricsSource::Kugou]);
        c.lyrics.move_source(1, false);
        assert_eq!(c.lyrics.sources[2], LyricsSource::Kugou);
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).lyrics, c.lyrics);
    }

    #[test]
    fn fusion_defaults_keep_legacy_values_and_allow_partial_sections() {
        let c = Config::parse("[look]\ntint = 0.7\n[home]\nmedia = false");
        assert_eq!((c.look.preset, c.look.tint, c.home.media), (GlassPreset::Classic, 0.7, false));
        assert_eq!(c.lyrics.sources, [LyricsSource::Qishui, LyricsSource::Netease, LyricsSource::QqMusic, LyricsSource::Kugou, LyricsSource::Lrclib]);
        assert_eq!(c.widgets.items.len(), 7);
        assert!(c.widgets.items.iter().map(|w| w.kind).eq(DesktopWidgetKind::ALL.iter().copied()));
        assert!(c.widgets.items.iter().all(|w| !w.enabled));
        let mut partial = Config::parse("[top_bar]\nisland_style = 'notch'\n[lyrics]\nbilingual = false\n[widgets]\nlocked = true");
        assert_eq!(partial.top_bar, TopBarCfg { island_style: IslandStyle::Notch, ..Default::default() });
        assert_eq!(partial.lyrics, LyricsCfg { bilingual: false, ..Default::default() });
        assert_eq!(partial.widgets, WidgetsCfg { locked: true, ..Default::default() });
        partial.widgets.items[2].enabled = true;
        partial.widgets.countdowns.push(CountdownItem { id: "1".into(), title: "New year".into(), target_date: "2027-01-01".into() });
        partial.lyrics.track_offsets.insert("title|artist".into(), -175);
        for &preset in GlassPreset::ALL {
            partial.look.preset = preset;
            assert_eq!(Config::parse(&toml::to_string_pretty(&partial).unwrap()), partial);
        }
    }

    #[test]
    fn default_profile_uses_only_the_bottom_bar() {
        for c in [Config::default(), Config::parse(""), Config::parse("[top_bar]\nreserve_space = true")] {
            assert_eq!(c.bar.edge, Edge::Bottom);
            assert!(!c.top_bar.enabled && !c.bottom_status_deduped());
            assert!(c.show_home_media() && !c.alerts_in_top_island());
        }
    }

    #[test]
    fn legacy_top_bar_is_reset_once_and_opt_in_survives_restart() {
        let dir = crate::test_dir("v211-top-bar");
        let roaming = dir.join("roaming.toml");
        let local = dir.join("config.toml");
        for legacy in [
            "[home]\nmedia = true",
            "[top_bar]\nenabled = true\nreserve_space = true",
            "[top_bar]\nenabled = true\nauto_dedup_bottom_status = true\nroute_alerts_to_island = true",
            "[top_bar]\nenabled = false",
            r#"{"top_bar":{"enabled":true}}"#,
        ] {
            std::fs::write(&roaming, legacy).unwrap();
            let mut cfg = Config::load_at_startup(&roaming, &local);
            assert!(!cfg.top_bar.enabled && cfg.top_bar.v211_topbar_default_off);
            assert_eq!(cfg.top_bar.reserve_space, legacy.contains("reserve_space"));
            assert_eq!(std::fs::read_to_string(&roaming).unwrap(), legacy);
            let saved = std::fs::read_to_string(&local).unwrap();
            assert!(saved.contains("v211_topbar_default_off = true"));
            assert_eq!(Config::load_at_startup(&local, &local), cfg);
            cfg.top_bar.enabled = true;
            cfg.save(&local).unwrap();
            assert_eq!(Config::load_at_startup(&local, &local), cfg);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn top_bar_routing_respects_independent_preferences() {
        let mut c = Config::default();
        c.home.media = true;
        c.top_bar.enabled = true;
        assert!(!c.show_home_media() && c.alerts_in_top_island() && c.bottom_status_deduped());
        c.top_bar.route_alerts_to_island = false;
        c.top_bar.auto_dedup_bottom_status = false;
        assert!(!c.show_home_media() && !c.alerts_in_top_island() && !c.bottom_status_deduped());
        c.top_bar = TopBarCfg { enabled: true, island_enabled: false, ..Default::default() };
        assert!(c.show_home_media() && !c.alerts_in_top_island() && !c.bottom_status_deduped());
        c.top_bar = TopBarCfg { enabled: false, ..Default::default() };
        assert!(c.show_home_media() && !c.alerts_in_top_island() && !c.bottom_status_deduped());
        c.home.media = false;
        assert!(!c.show_home_media());
    }

    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.muted_badge_apps.push("T3 Code".into());
        c.bar.drawer_groups.insert("T3 Code".into(), "常用".into());
        c.bar.app_order = vec!["Gemini".into(), "T3 Code".into()];
        c.bar.layouts.insert("办公".into(), vec![LayoutCell { bounds: [0., 0., 0.5, 1.], id: "T3 Code".into(), launch: true, ..Default::default() }]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        // A legacy flat bar migrates to the categorized layout with a tray slot.
        let legacy = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(legacy.bar.tray_pins.is_empty() && legacy.bar.order.contains(&Island::Tray));
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"desk-work\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }

    #[test]
    fn pin_targets_roundtrip_and_legacy_toml_omits_empty_table() {
        let legacy = Config::parse("[bar]\npins = ['Steam']\n");
        assert!(legacy.bar.pin_targets.is_empty());
        let saved_legacy = toml::to_string_pretty(&legacy).unwrap();
        assert!(!saved_legacy.contains("pin_targets"), "empty pin_targets must not be serialized");

        let mut c = Config::default();
        let lnk = r"C:\Users\carey\Desktop\T3 Launch.lnk".to_string();
        c.bar.pins = Some(vec!["Steam".into(), lnk.clone()]);
        c.bar.pin_targets.insert(
            lnk.clone(),
            LaunchTarget {
                exe: r"C:\Windows\System32\wscript.exe".into(),
                args: r#""C:\Tools\t3.vbs""#.into(),
                workdir: r"C:\Tools".into(),
                name: "T3 Launch".into(),
            },
        );
        let restored = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(restored.bar.pin_targets, c.bar.pin_targets);
        assert_eq!(restored, c);
    }
}

#[test]
fn material_modes_and_legacy_icons() {
    use MaterialTheme::*;
    let follow = MaterialMode::default();
    assert_eq!(follow.resolve(false, true), PorcelainWhite);
    assert_eq!(follow.resolve(true, false), MatteObsidian);
    assert_eq!(follow.resolve(true, true), TranslucentFrost);
    for &t in MaterialTheme::ALL {
        for &style in IconStyle::ALL {
            let mut c = Config::default();
            c.bar.material_mode = MaterialMode::Manual(t);
            c.bar.icon_style = style;
            let restored = Config::parse(&toml::to_string(&c).unwrap());
            assert_eq!(restored.bar.material_mode.resolve(false, false), t);
            assert_eq!(restored.bar.material_mode.resolve(true, true), t);
            assert_eq!(restored.bar.icon_style, style);
        }
    }
    assert_eq!(Config::parse("[bar]\njelly_icons = true").bar.icon_style, IconStyle::Tactile3D);
    assert_eq!(Config::parse(r#"{"bar":{"jelly_icons":false}}"#).bar.icon_style, IconStyle::Classic);
}

#[test]
fn old_bar_enables_tactile_and_grouping_and_preserves_opt_out() {
    let mut b: Bar = toml::from_str("icon_size = 26.0").unwrap();
    assert!(b.icon_style == IconStyle::Tactile3D && b.group_apps);
    b.icon_style = IconStyle::Classic;
    b.group_apps = false;
    let restored: Bar = toml::from_str(&toml::to_string(&b).unwrap()).unwrap();
    assert!(restored.icon_style == IconStyle::Classic && !restored.group_apps);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockPolicy {
    AlwaysShow,
    SmartFullscreenAutoHide,
    Disabled,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DesktopScope {
    #[default]
    ActiveMonitor,
    AllMonitors,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperFit {
    #[default]
    SmartUltrawide,
    Cover,
    Contain,
}

impl Bar {
    pub fn policy(&self, name: &str, primary: bool) -> DockPolicy {
        self.monitor_policies.get(name).or_else(|| self.monitor_policies.get(if primary { "primary" } else { "secondary" })).copied().unwrap_or(if primary {
            DockPolicy::AlwaysShow
        } else {
            DockPolicy::SmartFullscreenAutoHide
        })
    }
    pub fn hidden_by_fullscreen(&self, name: &str, primary: bool) -> bool {
        match self.policy(name, primary) {
            DockPolicy::AlwaysShow => primary && self.hide_in_fullscreen,
            DockPolicy::SmartFullscreenAutoHide => true,
            DockPolicy::Disabled => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayProfile {
    pub screen_plans: BTreeMap<String, String>,
    pub zones: Vec<DesktopFenceZone>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub monitor_stacks: BTreeMap<String, FenceMonitorStack>,
    pub layouts: BTreeMap<String, Vec<LayoutCell>>,
    pub current_layout: String,
}

impl Config {
    // Keep the active geometry inline so older readers and every editor still see it.
    pub fn display_profile(&self) -> DisplayProfile {
        DisplayProfile {
            screen_plans: self.bar.screen_plans.clone(),
            zones: self.fences.zones.clone(),
            monitor_stacks: self.fences.monitor_stacks.clone(),
            layouts: self.bar.layouts.clone(),
            current_layout: self.bar.current_layout.clone(),
        }
    }
    pub fn apply_display(&mut self, profile: DisplayProfile) {
        self.bar.screen_plans = profile.screen_plans;
        self.fences.zones = profile.zones;
        self.fences.monitor_stacks = profile.monitor_stacks;
        self.bar.layouts = profile.layouts;
        self.bar.current_layout = profile.current_layout;
    }
    pub fn select_display(&mut self, key: String) {
        if key.is_empty() || key == self.topology {
            return;
        }
        if !self.topology.is_empty() {
            self.profiles.insert(self.topology.clone(), self.display_profile());
            if let Some(p) = self.profiles.remove(&key) {
                self.apply_display(p);
            }
        }
        self.topology = key;
    }
}
