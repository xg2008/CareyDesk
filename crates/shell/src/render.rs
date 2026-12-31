//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [pl] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_polish(has("pl"));
        let gfx = Gfx::new()?;
        if args.first().is_some_and(|s| s == "cursors") {
            return cursor_gallery(&gfx, args.get(1).map_or("out.png", String::as_str));
        }
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "multimonitor" && args.len() >= 3 {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            return multi_monitor(&gfx, &mut st, std::path::Path::new(&args[1]), std::path::Path::new(&args[2]));
        }
        if name == "material-audit" {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            return material_audit(&gfx, &mut st, args.get(1).map_or("out.png", String::as_str));
        }
        if name == "tactile-panels" {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            return panel_gallery(&gfx, &mut st, args.get(1).map_or("out.png", String::as_str));
        }
        if matches!(name, "tactile-3materials" | "tactile-8sculptures") {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            return tactile_gallery(&gfx, &mut st, name, args.get(1).map_or("out.png", String::as_str));
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && *a != "pl" && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        if !has("pl")
            && (has("zh")
                || matches!(
                    name,
                    "search-pinyin-doc"
                        | "settings-search"
                        | "convert-ring"
                        | "fences"
                        | "home"
                        | "bar"
                        | "settings-topbar"
                        | "settings-widgets"
                        | "settings-player"
                        | "settings-look"
                        | "settings-tools"
                        | "settings-sync"
                        | "confirm-uninstall"
                        | "about"
                        | "top-menu"
                ))
        {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
        }
        if name == "fences" {
            return fences(&gfx, &mut st, scale, args.get(1).map_or("out.png", String::as_str));
        }
        if name == "fence-stow-review" {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            return fence_stow_review(&gfx, &mut st, args.get(1).map_or("fence_stow_review.jpg", String::as_str));
        }
        if name == "fence-accordion-review" {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            let quality = val("quality").and_then(|s| s.parse::<f32>().ok());
            return fence_accordion_review(&gfx, &mut st, args.get(1).map_or("fence_accordion_review.jpg", String::as_str), quality);
        }
        if name == "smoked-glass-review" {
            smooth_core::i18n::set_lang(smooth_core::config::Lang::Zh, false);
            let quality = val("quality").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.84);
            return smoked_glass_review(&gfx, &mut st, args.get(1).map_or("smoked_glass_review.jpg", String::as_str), val("wall"), quality);
        }
        if name == "desktop-widgets" {
            pick(&mut st, "player-vinyl");
            st.cfg.widgets.clock_analog = has("analog");
            st.cfg.widgets.countdowns.push(smooth_core::config::CountdownItem { id: "preview".into(), title: "夏日旅行".into(), target_date: "2026-06-27".into() });
            return gallery(&gfx, &st, scale, args.get(1).map_or("out.png", String::as_str));
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        if matches!(name, "bar-jelly" | "bar-jelly-playing") {
            st.cfg.bar.icon_style = smooth_core::config::IconStyle::Jelly3D;
            crate::icons::SIZE.store(192, std::sync::atomic::Ordering::Relaxed);
            st.cfg.bar.icon_size = 32.;
            for (i, rank) in [5, 2, 2, 3, 4, 1, 0, 6].into_iter().enumerate() {
                let task = &mut st.tasks[i];
                task.pinned = i < 7;
                st.cfg.bar.drawer_groups.insert(task.id.clone(), smooth_core::config::Bar::DEFAULT_GROUPS[rank].1.into());
            }
            st.cfg.bar.icons.insert("Notes".into(), crate::careydesk::ICON_CROWN.into());
            for name in ["CareyFiles", "CareyPhoto", "CareyDisk"] {
                let path = crate::install::home().join("tools").join(format!("{name}.exe"));
                if path.is_file() {
                    let id = path.display().to_string();
                    st.tasks.push(Task { id: id.clone(), pinned: true, ..Default::default() });
                    st.apps.push(os::apps::App { id, name: name.into(), ..Default::default() });
                }
            }
            st.bin.count = 3;
        }
        if name == "drawer" {
            drawer_icons(&mut st);
        }
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let name = match name {
        "bar-jelly" => "bar",
        "bar-jelly-playing" => "bar-playing",
        other => other,
    };
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    if matches!(name, "home" | "bar" | "bar-playing" | "home-bar") {
        st.cfg.general.name = "示例用户".into();
        if name.starts_with("bar") {
            st.wins[0].title = "(3) Pictures".into();
            st.wins.iter_mut().find(|w| w.hwnd == 41).unwrap().title = "[120] Build".into();
            st.attention.insert(61);
        }
        st.now = st.day.at(20 * 60 + 29);
        if let Some(track) = &mut st.track {
            track.playing = name == "bar-playing";
            track.title = "窗外".into();
            if track.playing {
                track.rate = 1.25;
                st.lyrics = Some(smooth_core::lyrics::SyncedLyrics {
                    source: smooth_core::config::LyricsSource::Lrclib,
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    instrumental: false,
                    lines: smooth_core::lyrics::parse_lrc("[00:01.00]风吹过窗前，晚霞映在归途的河面上"),
                });
            }
        }
        if matches!(name, "home" | "home-bar") {
            let utc = os::util::now();
            st.stash = Default::default();
            let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_default();
            for (i, line) in [
                "会议纪要与下周安排",
                "调整相册封面",
                "https://www.rust-lang.org",
                "确认会议室预订",
                "分享演示稿",
                "周五下午三点见",
                "https://learn.microsoft.com",
                "活动照片",
                "记得带上两个转接头",
                "新项目资料已整理好",
            ]
            .iter()
            .enumerate()
            {
                let path = root.join("Web/Screen").join(format!("img10{}.jpg", i % 5)).to_string_lossy().into_owned();
                let image = (i % 3 == 1).then(|| os::image::load(&path, 4096).ok()).flatten();
                let (kind, info) = match image {
                    Some(p) => (StashKind::Image(path), Some(Picture { w: p.w, h: p.h, bytes: p.bgra.len() as u64 })),
                    None => (StashKind::Text(line.to_string()), None),
                };
                st.stash.push(kind, utc - (9 - i as i64) * 90, info);
            }
            st.stash.items[0].pinned = true;
        }
        st.cfg.bar.order = Config::default().bar.order;
        st.cfg.top_bar.enabled = false;
        st.code = None;
        st.events.clear();
        st.files_available = os::tools::tool_path("CareyFiles.exe").is_some();
    }
    Some(vec![match name {
        "home-bar" => return Some(vec![What::Home, What::Island(Island::Pill)]),
        "bar-menu" => What::Menu(Menu::Bar),
        "convert-doc" => {
            st.ring.files = vec!["通知.docx".into()];
            What::Convert
        }
        "files-menu" => What::Menu(Menu::Files),
        "bin-menu" => What::Menu(Menu::Bin),
        "bar" | "bar-playing" => {
            if st.wallpaper.is_none() {
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            return Some(vec![]);
        }
        "topbar" | "island" | "island-media" | "notch" | "player" | "player-vinyl" | "player-full" | "player-cover" => {
            st.code = None;
            st.cfg.top_bar.enabled = matches!(name, "topbar" | "island" | "island-media" | "notch");
            st.in_use.camera.push("Camera.exe".into());
            st.in_use.microphone.push("Meeting.exe".into());
            let t = st.track.as_ref()?;
            st.lyrics_key = t.song_key();
            st.lyrics = Some(smooth_core::lyrics::SyncedLyrics {
                title: t.title.clone(),
                artist: t.artist.clone(),
                source: smooth_core::config::LyricsSource::Lrclib,
                instrumental: false,
                lines: smooth_core::lyrics::parse_lrc("[01:15.00]列车驶过安静的小镇\n[01:21.00]窗边的灯火一盏盏亮起来\n[01:29.00]晚风翻过未读完的那一页"),
            });
            match name {
                "topbar" => What::TopBar,
                "island-media" => What::IslandMedia,
                "player" | "player-vinyl" | "player-full" | "player-cover" => {
                    st.cfg.lyrics.vinyl_style = name != "player-cover";
                    st.cfg.lyrics.bilingual = true;
                    st.lyrics.as_mut()?.lines = [
                        ("The last tram rounds the bay", "末班电车绕过海湾"),
                        ("A station clock turns blue", "站台的钟染上了蓝色"),
                        ("Your ticket marks the page", "车票夹在未读完的那页"),
                        ("Light spills across the window", "灯火漫过车窗"),
                        ("One more mile of open sea", "还有一英里的海面"),
                        ("A paper boat drifts by", "一艘纸船漂过"),
                        ("I trace the coast in silver", "我用银线描出海岸"),
                        ("Until the harbor fades", "直到港口渐渐隐去"),
                        ("And morning finds us here", "清晨在这里遇见我们"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (a, b))| smooth_core::lyrics::LyricLine { time_ms: 66000 + i as i64 * 5000, text: a.into(), translation: Some(b.into()) })
                    .collect();
                    What::Player { fullscreen: name == "player-full" }
                }
                "notch" => {
                    st.cfg.top_bar.island_style = smooth_core::config::IslandStyle::Notch;
                    What::TopIsland(st.cfg.top_bar.island_style)
                }
                _ => What::TopIsland(st.cfg.top_bar.island_style),
            }
        }
        "home" => What::Home,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "convert-ring" => {
            st.ring.files = vec!["海报.png".into(), "现场.jpg".into(), "封面.webp".into()];
            What::Convert
        }
        "search-pinyin-doc" => {
            st.drafts.insert(Field::Search, TextBox::new("wx"));
            st.field = Some(Field::Search);
            for name in ["微信", "微信开发者工具", "企业微信"] {
                st.apps.push(os::apps::App { id: name.into(), name: name.into(), ..Default::default() });
            }
            st.results = crate::search::results(st, "wx");
            let docs = [("渠道运营手册.pdf", "微信渠道使用 WX 标识，按周汇总访问量。"), ("活动方案.docx", "素材编号 WX-28，周五前完成首轮审核。")]
                .map(|(name, snippet)| smooth_core::doc_search::DocumentHit { path: std::path::Path::new("文档").join("工作资料").join(name), snippet: snippet.into() });
            crate::search::merge_files(st, "wx", vec![], docs.to_vec());
            st.selected = st.results.iter().position(|h| h.kind == crate::search::DOCUMENT).unwrap_or(0);
            What::Search
        }
        "drawer-pins" => {
            // Opt-in local preview of the same pins and categories as the running shell.
            st.cfg = crate::app::load_config();
            st.apps = os::apps::installed();
            st.shortcuts = os::apps::taskbar_pins();
            st.tasks.clear();
            st.wins.clear();
            st.owner.clear();
            st.taskbar_pins = crate::drawer::default_pins(st);
            st.drawer.only = true;
            st.drawer.pixels = 3840;
            What::Drawer
        }
        "drawer" => {
            for name in [
                "T3 Code",
                "Antigravity",
                "Gemini",
                "Codex",
                "ChatGPT",
                "Claude",
                "Kiro",
                "CareyDock",
                "微信",
                "企业微信",
                "飞书",
                "钉钉",
                "Chrome",
                "WPS",
                "Word",
                "Excel",
                "Notion",
                "Obsidian",
                "汽水音乐",
                "网易云音乐",
                "PotPlayer",
                "剪映",
                "Figma",
                "VS Code",
                "PowerShell",
                "CareyClash",
                "Google Drive",
                "115生活",
                "百度网盘",
                "CareyFiles",
                "CareyTaskMgr",
                "CareyPhoto",
                "CareyDisk",
                "CareyClean",
            ] {
                st.apps.push(os::apps::App { id: name.into(), name: name.into(), ..Default::default() });
            }
            st.taskbar_pins.extend(["T3 Code".into(), "微信".into(), "WPS".into()]);
            What::Drawer
        }
        "layout-editor" => {
            crate::arrange::prepare(st);
            What::LayoutEditor
        }
        "shutdown-picker" => What::PowerDialog(crate::energy::Dialog::Timer),
        "shutdown-minutes" => What::PowerDialog(crate::energy::Dialog::Pick(1)),
        "shutdown-hours" => What::PowerDialog(crate::energy::Dialog::Pick(0)),
        "layout-menu" => What::Menu(Menu::Layout),
        "badge-menu" => What::Menu(Menu::App("Notes".into())),
        "shutdown-warning" => What::PowerDialog(crate::energy::Dialog::Warning),
        "search-empty" => What::Search,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Search
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                _ => What::Clips,
            }
        }
        "about" => What::Settings(Page::About),
        "settings-search" => {
            st.cfg.search.doc_search_roots = vec!["桌面".into(), "文档".into()];
            What::Settings(Page::Search)
        }
        "settings-widgets" => {
            st.cfg.fences.enabled = true;
            let mut zone = crate::fences::new_zone("常用工作区");
            zone.folder_path = Some("桌面".into());
            st.cfg.fences.zones = vec![zone, crate::fences::new_zone("快捷收纳")];
            What::Settings(Page::Widgets)
        }
        "settings-tools" => What::Settings(Page::Tools),
        "settings-sync" => {
            st.sync_fields();
            What::Settings(Page::Sync)
        }
        "confirm-uninstall" => What::ConfirmUninstall,
        "top-menu" => What::TopMenu,
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" => What::Quick(Quick::Wifi),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-drawer" => What::Menu(Menu::DrawerApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                st.cfg.top_bar.enabled = false;
                // Keep the demo's upcoming meeting out of the search and playback previews.
                if matches!(mode, "idle" | "music" | "paused" | "agent" | "agents") {
                    st.events.clear();
                }
                match (mode, &mut st.track) {
                    ("music", _) => {}
                    ("paused", Some(t)) => t.playing = false,
                    _ => st.track = None,
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for name in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ] {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { tools: None, version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    draw_glass(p, st.pal, r, radius);
}
fn draw_glass(p: &Painter, pal: Palette, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill_gradient(r, radius, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
    p.stroke(r, radius, 1.0, pal.rim);
    if pal.preset.liquid() {
        p.stroke(r.inset(1.0, 1.0), (radius - 1.0).max(0.0), 0.75, pal.rim.alpha(pal.rim.a * 0.34));
    }
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        let colors = ui.c;
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            if let Drawn::Tactile(tile) = &s.draw {
                tile.draw(p, s.r, crate::tactile3d::Frame { phase: 0.48, energy: if tile.active() { 1. } else { 0. } });
            } else {
                draw_sprite(p, &colors, &s.draw, s.r);
            }
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                for s in &o.sprites {
                    if let Drawn::Tactile(tile) = &s.draw {
                        tile.draw(p, s.r, crate::tactile3d::Frame::default());
                    }
                }
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn fences(gfx: &Rc<Gfx>, st: &mut State, scale: f32, path: &str) -> Result<()> {
    let mut work = crate::fences::new_zone("产品研发");
    work.storage_root = Some(r"D:\Projects\产品研发".into());
    st.folders.insert(work.root().unwrap().into(), ["CareyDesk", "MediaDock", "T3 插件", "设计稿", "会议纪要.docx", "项目计划.xlsx", "参考图.png", "演示.pdf"].map(String::from).to_vec());
    let mut quick = crate::fences::new_zone("视频制作");
    quick.storage_root = Some(r"E:\Studio\视频制作".into());
    st.folders.insert(quick.root().unwrap().into(), ["脚本", "成片", "素材", "分镜表.xlsx"].map(String::from).to_vec());
    st.cfg.fences.zones = vec![work, quick];
    let ctx = Ctx { apps: 0, monitor: 1, w: 932., h: 526. };
    let (w, h) = ((ctx.w * scale) as u32, (ctx.h * scale) as u32);
    let bgra = gfx.offscreen(w, h, scale, |p| {
        p.fill_gradient(p.area(), 0., &[(0., rgb(0x1d4266)), (0.54, rgb(0x554b79)), (1., rgb(0xb46a7f))], true);
        for (i, r) in [rect(32., 32., 380., 270.), rect(32., 322., 380., 172.)].into_iter().enumerate() {
            glass(p, st, r, 22.);
            p.inner(r, |p| crate::fences::draw(&mut Ui::new(p, st, ctx), i));
        }
        let r = rect(436., 90., 464., 344.);
        glass(p, st, r, 22.);
        view(p, st, ctx, &What::Project(crate::project::Panel::Settings(0)), r);
    })?;
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

/// 4-panel native glass review collage (1600×1000) for fence stow button, macOS Genie mid-flight,
/// compact minimized bars with marquee comparison, and full 3-group native glass context menu.
fn fence_stow_review(gfx: &Rc<Gfx>, st: &mut State, path: &str) -> Result<()> {
    use smooth_compose::painter::Align;
    use smooth_core::config::{MaterialMode, MaterialTheme};

    st.cfg.bar.material_mode = MaterialMode::Manual(MaterialTheme::TranslucentFrost);
    st.pal = crate::tactile3d::palette(st.material());
    st.cfg.converter.ring_enabled = true;
    st.fence_undo_available = true;

    let mut carey = crate::fences::new_zone("自研产品 · Carey 生态");
    carey.id = "carey".into();
    carey.width = 480.0;
    carey.height = 340.0;
    let demo_paths = [
        r"D:\Demo\26-12-方舟-CareyDesk宣传素材",
        r"D:\Demo\26-12-方舟-CareyDock主仓",
        r"D:\Demo\26-12-方舟-CareyClash开源库",
        r"D:\Demo\26-12-方舟-CareyMD",
        r"D:\Demo\26-12-方舟-CareyDock验收",
        r"D:\Demo\26-12-方舟-CareyDock整合包",
    ];
    for p in demo_paths {
        carey.folder_paths.push(p.into());
        st.fence_dirs.insert(p.into(), true);
        st.fence_meta.insert(p.into(), crate::fences::FenceEntryMeta { is_dir: true, modified: 1700000000 });
    }

    let mut film_bar = crate::fences::new_zone("IP 与 AI 影视项目");
    film_bar.id = "film".into();
    film_bar.collapsed = true;
    film_bar.width = 480.0;
    film_bar.height = 360.0;

    let mut normal_bar = crate::fences::new_zone("自研产品 · Carey 生态");
    normal_bar.id = "normal-bar".into();
    normal_bar.collapsed = true;
    normal_bar.width = 480.0;

    let mut long_bar = crate::fences::new_zone("26-12-方舟-玺罡文旅前端与PUR活动采购站核心界面设计、组件规范及4K宽屏全量联检归档工作区");
    long_bar.id = "long-bar".into();
    long_bar.collapsed = true;
    long_bar.width = 480.0;

    st.cfg.fences.zones = vec![carey, film_bar, normal_bar, long_bar];

    let (w, h) = (1600u32, 1000u32);
    let ctx = Ctx { apps: 0, monitor: 1, w: 1600.0, h: 1000.0 };
    let pal = st.pal;
    let sh = &gfx.shared;

    let bgra = gfx.offscreen(w, h, 1.0, |p| {
        // Rich liquid-glass desktop backdrop so translucent frosted panels stand out cleanly.
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x0d1b32)), (0.48, rgb(0x1e3256)), (1.0, rgb(0x3a2a54))], true);
        p.fill_gradient(rect(0.0, 0.0, 1600.0, 1000.0), 0.0, &[(0.0, rgb(0x285680).alpha(0.32)), (0.5, rgb(0x6d3f75).alpha(0.20)), (1.0, rgb(0x11192d).alpha(0.45))], false);
        // Subtle 2×2 review grid dividers.
        p.line((800.0, 16.0), (800.0, 984.0), 1.0, Color::WHITE.alpha(0.18));
        p.line((16.0, 500.0), (1584.0, 500.0), 1.0, Color::WHITE.alpha(0.18));

        let badge = |p: &Painter, x: f32, y: f32, num: &str, title: &str| {
            let pill = rect(x, y, 28.0, 22.0);
            p.fill(pill, 11.0, pal.accent.alpha(0.88));
            p.text(num, pill, Ui::style(12.0, 700, pal.on_accent, Align::Center));
            p.text(title, rect(x + 36.0, y, 720.0, 22.0), Ui::style(14.0, 650, Color::WHITE.alpha(0.95), Align::Left));
        };

        // ── Panel 1: Expanded fence showing top-right Stow button ────────────────────────
        badge(p, 28.0, 20.0, "01", "展开态收纳区 · 右上角新增收纳按钮（悬停提示“收纳为横条”）");
        let p1_rect = rect(148.0, 78.0, 504.0, 344.0);
        draw_glass(p, pal, p1_rect, 22.0);
        p.inner(p1_rect, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), 0, None, 0.0, false));
        // Subtle accent focus ring around the new Stow button + native tooltip preview.
        let stow_ring = rect(p1_rect.right() - 40.0, p1_rect.y + 8.0, 30.0, 30.0);
        p.stroke(stow_ring.inset(-3.0, -3.0), 10.0, 2.0, pal.accent);
        let tip_what = What::Tip("收纳为横条".into());
        let tip_sz = views::size(st, sh, ctx, &tip_what);
        let tip_r = rect(stow_ring.right() - tip_sz.0, stow_ring.bottom() + 8.0, tip_sz.0, tip_sz.1);
        draw_glass(p, pal, tip_r, 8.0);
        view(p, st, ctx, &tip_what, tip_r);

        // ── Panel 2: macOS Genie stow animation frozen at t = 0.45 ───────────────────────
        badge(p, 828.0, 20.0, "02", "macOS 神奇收纳动画中段定格（t = 0.45 · 向上吸入 + 底边收窄 + 渐隐）");
        let p2_origin = rect(948.0, 78.0, 504.0, 344.0);
        // Ghost outline of original expanded footprint for clear before/mid comparison.
        p.stroke(p2_origin, 22.0, 1.2, Color::WHITE.alpha(0.24));
        p.text("原展开态轮廓（504 × 344 DIP）", rect(p2_origin.x, p2_origin.bottom() - 26.0, p2_origin.w, 20.0), Ui::style(11.5, 400, Color::WHITE.alpha(0.55), Align::Center));
        let genie_mid = crate::fences::sample_genie(crate::fences::StowDirection::Stow, 0.45, p2_origin.h, crate::fences::STOW_HEIGHT, false);
        p.inner(p2_origin, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), 0, Some(genie_mid), 0.0, true));
        // Downward/upward pinch callout metrics.
        let metrics = format!(
            "t = 0.45   ·   当前高度 {:.0} DIP   ·   底边收窄 {:.1}%   ·   内容透明度 {:.0}%   ·   纵向压缩 {:.0}%",
            genie_mid.height,
            genie_mid.bottom_inset_ratio * 100.0,
            genie_mid.content_opacity * 100.0,
            genie_mid.content_scale_y * 100.0
        );
        let metric_bar = rect(864.0, 444.0, 672.0, 30.0);
        p.fill(metric_bar, 15.0, Color::BLACK.alpha(0.32));
        p.stroke(metric_bar, 15.0, 1.0, Color::WHITE.alpha(0.18));
        p.text(&metrics, metric_bar, Ui::style(12.0, 500, pal.accent, Align::Center));

        // ── Panel 3: Compact minimized bars + long-title Marquee (t=0.0s vs t=2.5s) ─────
        badge(p, 28.0, 520.0, "03", "最小化仅主题细横条 · 普通标题与超长标题滚动播放对比（Marquee）");
        let bar_x = 148.0;
        let bar_w = 504.0;
        let bar_h = crate::fences::STOW_HEIGHT;
        let long_title = &st.cfg.fences.zones[3].title;
        let viewport_w = crate::fences::stowed_title_rect(bar_w, bar_h).w;
        let long_w = sh.measure(long_title, 13.5, 600, None).0;
        let m0 = crate::fences::sample_marquee(long_w, viewport_w, 0.0, false, true);
        let m25 = crate::fences::sample_marquee(long_w, viewport_w, 2.5, false, true);

        let bars = [
            (586.0, 2usize, 0.0f32, "普通标题细横条（未溢出 · 0 额外重绘，仅保留主题与轻量展开按钮）"),
            (704.0, 3usize, m0.offset, "超长标题细横条 · t = 0.0s（起始停顿 1.2s，offset = 0.0 DIP，严格裁剪）"),
            (822.0, 3usize, m25.offset, "超长标题细横条 · t = 2.5s（36 DIP/s 平滑滚动，绝不压到右侧展开按钮）"),
        ];
        for (y, zone_idx, offset, caption) in bars {
            p.text(caption, rect(bar_x, y - 24.0, 620.0, 20.0), Ui::style(12.5, 500, Color::WHITE.alpha(0.84), Align::Left));
            let br = rect(bar_x, y, bar_w, bar_h);
            draw_glass(p, pal, br, bar_h * 0.5);
            p.inner(br, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), zone_idx, None, offset, false));
        }
        let m_info = format!("文本宽度 {:.0} DIP  >  安全视口 {:.0} DIP  ·  t=2.5s 偏移 {:.1} DIP  ·  悬停即暂停", long_w, viewport_w, m25.offset);
        let info_bar = rect(112.0, 916.0, 576.0, 30.0);
        p.fill(info_bar, 15.0, Color::BLACK.alpha(0.32));
        p.stroke(info_bar, 15.0, 1.0, Color::WHITE.alpha(0.18));
        p.text(&m_info, info_bar, Ui::style(12.0, 500, pal.accent, Align::Center));

        // ── Panel 4: Right-click on minimized bar -> full 3-group native glass menu ──────
        badge(p, 828.0, 520.0, "04", "最小化横条右键 · 完整三组原生玻璃菜单（视图收纳 / 智能整理 / 快捷管理）");
        let p4_bar = rect(912.0, 554.0, 504.0, bar_h);
        draw_glass(p, pal, p4_bar, bar_h * 0.5);
        p.inner(p4_bar, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), 1, None, 0.0, false));
        // Subtle right-click indicator on the bar.
        let click_pt = (p4_bar.x + 178.0, p4_bar.cy() + 4.0);
        p.circle(click_pt.0, click_pt.1, 6.0, pal.accent.alpha(0.35));
        p.circle(click_pt.0, click_pt.1, 2.8, pal.accent);

        let menu_what = What::Menu(Menu::Fence(1));
        let menu_sz = views::size(st, sh, ctx, &menu_what);
        let menu_r = rect(click_pt.0 + 4.0, p4_bar.bottom() + 8.0, menu_sz.0, menu_sz.1);
        draw_glass(p, pal, menu_r, views::radius(&menu_what, menu_r.h));
        view(p, st, ctx, &menu_what, menu_r);

        // Right-side clean group annotations beside the menu for quick visual review.
        let anno_x = menu_r.right() + 20.0;
        let groups = [
            (menu_r.y + 42.0, "第一组 · 视图与收纳", "单区展开/收纳 + 整体波浪收纳/展开"),
            (menu_r.y + 148.0, "第二组 · 智能整理与兜底", "YY-MM-前缀规范 + 快照无损撤销"),
            (menu_r.y + 276.0, "第三组 · 快捷管理", "重命名 / 排序 / 锁定 / 文件管理器 / 新建"),
        ];
        for (gy, head, sub) in groups {
            p.line((menu_r.right() + 6.0, gy + 10.0), (anno_x - 4.0, gy + 10.0), 1.0, pal.accent.alpha(0.6));
            p.text(head, rect(anno_x, gy - 4.0, 260.0, 18.0), Ui::style(12.5, 650, pal.accent, Align::Left));
            p.text(sub, rect(anno_x, gy + 16.0, 260.0, 18.0), Ui::style(11.0, 400, Color::WHITE.alpha(0.75), Align::Left));
        }
    })?;

    let out_path = std::path::Path::new(path);
    if let Some(parent) = out_path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    if out_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")) {
        os::image::save_jpg(out_path, &Pixels { w, h, bgra }, 0.88)
    } else {
        os::image::save_png(out_path, &Pixels { w, h, bgra })
    }
}

/// 1440×1080 offscreen review collage:
/// Top 2×2 grid renders real smoked-glass fence layout & accordion stack engine
/// (1: pre-stack 4 symmetrical zones, 2: docked left stack with long marquee title,
///  3: accordion item 2 expanded zero-overlap, 4: accordion last item 4 expanded with Dock safety clamp).
/// Bottom strip shows high-magnification 3-theme fence titlebar & vector button comparison.
fn fence_accordion_review(gfx: &Rc<Gfx>, st: &mut State, path: &str, quality_override: Option<f32>) -> Result<()> {
    use crate::fences::{
        draw_fence_button, enter_monitor_stack, toggle_accordion_item, FenceBtnKind, FenceBtnState, FenceEntryMeta, STOW_HEIGHT,
    };
    use smooth_compose::painter::Align;
    use smooth_core::config::{FenceStackSide, MaterialMode, MaterialTheme};

    st.cfg.bar.material_mode = MaterialMode::Manual(MaterialTheme::TranslucentFrost);
    st.cfg.converter.ring_enabled = true;
    st.pal = crate::tactile3d::palette(MaterialTheme::TranslucentFrost);

    // Prepare 4 realistic Chinese zones inside a 960×494 logical desktop scene (matches 688×354 frame aspect 1:1 -> zero crop).
    let desktop_w = 960.0f32;
    let desktop_h = 494.0f32;
    let topbar_h = 26.0f32;
    let dock_h = 44.0f32;
    let safe_work = rect(0.0, topbar_h, desktop_w, desktop_h - topbar_h - dock_h); // y=26..450 (h=424)

    let make_zones = |st: &mut State| -> Vec<smooth_core::config::DesktopFenceZone> {
        let defs: [(&str, &str, f32, f32, f32, f32, &[&str]); 4] = [
            (
                "z1",
                "自研产品 · Carey 生态",
                36.0,
                36.0,
                410.0,
                168.0,
                &[r"D:\Demo\26-12-方舟-CareyDesk", r"D:\Demo\26-12-方舟-CareyDock", r"D:\Demo\26-12-方舟-CareyClash"],
            ),
            (
                "z2",
                "AI 创作与影视分镜工作区",
                36.0,
                214.0,
                410.0,
                226.0,
                &[
                    r"D:\Demo\26-12-白羊-暗影分镜脚本",
                    r"D:\Demo\26-12-方舟-关键帧母版",
                    r"D:\Demo\26-12-方舟-音效与混音",
                    r"D:\Demo\26-12-方舟-成片交付.mp4",
                    r"D:\Demo\26-12-方舟-封面海报.png",
                    r"D:\Demo\26-12-方舟-审片记录.md",
                ],
            ),
            (
                "z3",
                "26-12-方舟-玺罡文旅前端与PUR活动采购站核心界面规范与4K联检归档",
                514.0,
                36.0,
                410.0,
                168.0,
                &[r"D:\Demo\26-12-文旅-主视觉设计", r"D:\Demo\26-12-PUR-活动采购站"],
            ),
            (
                "z4",
                "客户交付与年度复盘归档",
                514.0,
                214.0,
                410.0,
                226.0,
                &[
                    r"D:\Demo\26-12-客户-合同与报价单",
                    r"D:\Demo\26-12-客户-终审素材包",
                    r"D:\Demo\26-12-方舟-年度工作复盘",
                    r"D:\Demo\26-12-方舟-多机同步快照",
                    r"D:\Demo\26-12-方舟-发版清单.md",
                    r"D:\Demo\26-12-方舟-备份校验.txt",
                ],
            ),
        ];
        let mut out = Vec::new();
        for (id, title, x, y, w, h, files) in defs {
            let mut z = crate::fences::new_zone(title);
            z.id = id.into();
            z.x = x;
            z.y = y;
            z.width = w;
            z.height = h;
            z.placed = true;
            for &f in files {
                let is_dir = !f.contains('.');
                z.folder_paths.push(f.into());
                st.fence_dirs.insert(f.into(), is_dir);
                st.fence_meta.insert(f.into(), FenceEntryMeta { is_dir, modified: 1700000000 });
            }
            out.push(z);
        }
        out
    };

    // Helper to render one 920×500 simulated smoked-glass desktop scene into a Bitmap.
    let render_scene = |st: &State, draw_safety_guide: bool, highlight_idx: Option<usize>| -> Result<Rc<Bitmap>> {
        let pal = crate::tactile3d::palette(MaterialTheme::TranslucentFrost);
        let scene_ctx = Ctx { apps: 0, monitor: 1, w: desktop_w, h: desktop_h };
        let px = gfx.offscreen(desktop_w as u32, desktop_h as u32, 1.0, |p| {
            // Warm neutral smoked-obsidian studio wallpaper (zero cold blue cast).
            p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x161412)), (0.52, rgb(0x27211a)), (1.0, rgb(0x141312))], true);
            p.fill_gradient(
                p.area(),
                0.0,
                &[(0.0, rgb(0x463623).alpha(0.32)), (0.55, rgb(0x221d18).alpha(0.18)), (1.0, rgb(0x0c0b0a).alpha(0.55))],
                false,
            );
            // Subtle warm gold light arch so translucency is unmistakable.
            p.circle(desktop_w * 0.68, desktop_h * 0.34, 190.0, rgb(0xdfb368).alpha(0.08));
            p.circle(desktop_w * 0.24, desktop_h * 0.66, 150.0, rgb(0xf4eee2).alpha(0.05));

            // TopBar chrome.
            let tb = rect(0.0, 0.0, desktop_w, topbar_h);
            p.fill(tb, 0.0, rgb(0x141312).alpha(0.78));
            p.line((0.0, topbar_h), (desktop_w, topbar_h), 1.0, rgb(0xf4eee2).alpha(0.16));
            p.text("CareyDesk", rect(14.0, 0.0, 120.0, topbar_h), Ui::style(11.5, 650, rgb(0xf4eee2).alpha(0.9), Align::Left));
            p.text("12月31日  21:20", rect(desktop_w - 150.0, 0.0, 136.0, topbar_h), Ui::style(11.0, 500, rgb(0xf4eee2).alpha(0.75), Align::Right));
            // Dynamic Island pill.
            let isl = rect(desktop_w * 0.5 - 66.0, 4.0, 132.0, 18.0);
            p.fill(isl, 9.0, rgb(0x0d0c0b));
            p.stroke(isl, 9.0, 0.8, rgb(0xf4eee2).alpha(0.24));

            // Bottom floating Dock strip.
            let dock = rect(desktop_w * 0.5 - 196.0, desktop_h - dock_h + 6.0, 392.0, 32.0);
            p.fill(dock, 16.0, rgb(0x1c1b1a).alpha(0.84));
            p.stroke(dock, 16.0, 1.0, rgb(0xf4eee2).alpha(0.32));
            for k in 0..8 {
                let ic = rect(dock.x + 18.0 + k as f32 * 45.0, dock.cy() - 10.0, 20.0, 20.0);
                p.fill(ic, 6.0, if k == 3 { rgb(0xdfb368).alpha(0.82) } else { rgb(0x3a3631).alpha(0.9) });
                p.stroke(ic, 6.0, 0.8, rgb(0xf4eee2).alpha(0.3));
            }

            // Optional safety-boundary guide proving zero collision with TopBar & Dock.
            if draw_safety_guide {
                let y_bot = safe_work.bottom();
                let mut x = 16.0;
                while x < desktop_w - 16.0 {
                    p.round_line((x, y_bot), ((x + 10.0).min(desktop_w - 16.0), y_bot), 1.2, rgb(0xdfb368).alpha(0.65));
                    x += 18.0;
                }
                p.text(
                    "▲ Dock 安全区底线（严禁压挡底栏）",
                    rect(desktop_w - 266.0, y_bot - 22.0, 250.0, 18.0),
                    Ui::style(11.0, 600, rgb(0xdfb368).alpha(0.92), Align::Right),
                );
            }

            // Paint every fence zone via the real fences::draw_with_hover renderer!
            for (idx, z) in st.cfg.fences.zones.iter().enumerate() {
                let h = if z.collapsed { STOW_HEIGHT } else { z.height };
                let r = rect(z.x, z.y, z.width, h);
                let rad = if z.collapsed { STOW_HEIGHT * 0.5 } else { 20.0 };
                draw_glass(p, pal, r, rad);
                if highlight_idx == Some(idx) {
                    p.stroke(r.inset(-2.0, -2.0), rad + 2.0, 1.8, rgb(0xdfb368).alpha(0.92));
                }
                let hover_spot = if highlight_idx == Some(idx) { Some(0) } else { None };
                p.inner(r, |p| crate::fences::draw_with_hover(&mut Ui::new(p, st, scene_ctx), idx, None, 0.0, false, hover_spot));
            }
        })?;
        Ok(Bitmap::new(desktop_w as u32, desktop_h as u32, px))
    };

    // Scene 1: Before overall stow (4 symmetrical expanded zones).
    st.cfg.fences.enabled = true;
    st.cfg.fences.stack_side = FenceStackSide::Left;
    st.cfg.fences.monitor_stacks.clear();
    st.cfg.fences.zones = make_zones(st);
    let scene1 = render_scene(st, false, None)?;

    // Scene 2: After clicking「整体收纳」-> neatly stacked on Left edge.
    let _ = enter_monitor_stack(&mut st.cfg.fences, "primary", &[0, 1, 2, 3], safe_work, 1.0);
    let scene2 = render_scene(st, false, None)?;

    // Scene 3: Accordion click item 2 (index 1) -> pushes item 3 & 4 down cleanly with zero overlap.
    let _ = toggle_accordion_item(&mut st.cfg.fences, "primary", 1, safe_work, 1.0);
    let scene3 = render_scene(st, true, Some(1))?;

    // Scene 4: Accordion click last item 4 (index 3) -> pushes stack upward & clamps cleanly above bottom Dock.
    if let Some(Some(home)) = st.cfg.fences.zones.get_mut(3).map(|z| &mut z.stack_home) {
        home[3] = 276;
    }
    let _ = toggle_accordion_item(&mut st.cfg.fences, "primary", 3, safe_work, 1.0);
    let scene4 = render_scene(st, true, Some(3))?;

    // Compose the final review canvas natively at 1280×960 (exact 8/9 vector scale of 1440×1080 -> crisp & 80-95 KB).
    let (w, h) = (1280u32, 960u32);
    let scale = w as f32 / 1440.0;
    let bgra = gfx.offscreen(w, h, scale, |p| {
        // Warm smoked dark backdrop (zero blue cast).
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x11100f)), (0.5, rgb(0x181512)), (1.0, rgb(0x0f0e0d))], false);

        // Top master title bar.
        p.fill(rect(0.0, 0.0, 1440.0, 38.0), 0.0, rgb(0x0b0a09).alpha(0.92));
        p.line((0.0, 38.0), (1440.0, 38.0), 1.0, rgb(0xf4eee2).alpha(0.16));
        p.text(
            "CareyDesk · 收纳区整体排齐栈 & 手风琴挤开展开 + 三主题标题栏矢量按钮审看图",
            rect(18.0, 0.0, 960.0, 38.0),
            Ui::style(15.0, 650, rgb(0xf4eee2), Align::Left),
        );
        p.text(
            "真实渲染管线与布局引擎  ·  1280×960  ·  烟熏玻璃零蓝偏",
            rect(980.0, 0.0, 442.0, 38.0),
            Ui::style(12.0, 500, rgb(0xdfb368), Align::Right),
        );

        // 2×2 upper grid cells (each 704 × 394).
        let cells: [(f32, f32, &str, &str, &Bitmap); 4] = [
            (12.0, 46.0, "01", "整体收纳前 · 左右对称 4 个烟熏玻璃收纳区", &scene1),
            (724.0, 46.0, "02", "点击「整体收纳」后 · 左侧排齐 4 条横条栈（含超长标题）", &scene2),
            (12.0, 448.0, "03", "手风琴点第 2 条展开 · 第 1 条在上，第 3、4 条整齐挤到下方", &scene3),
            (724.0, 448.0, "04", "手风琴点第 4 条（末项）展开 · 上推并贴合底栏安全区零遮挡", &scene4),
        ];
        for (cx, cy, num, title, bmp) in cells {
            let card = rect(cx, cy, 704.0, 394.0);
            p.fill(card, 12.0, rgb(0x1b1917));
            p.stroke(card, 12.0, 1.0, rgb(0xf4eee2).alpha(0.20));
            let pill = rect(cx + 10.0, cy + 7.0, 26.0, 20.0);
            p.fill(pill, 10.0, rgb(0xdfb368));
            p.text(num, pill, Ui::style(11.5, 700, rgb(0x141210), Align::Center));
            p.text(title, rect(cx + 42.0, cy + 6.0, 652.0, 22.0), Ui::style(13.0, 650, rgb(0xf4eee2), Align::Left));
            let frame = rect(cx + 8.0, cy + 32.0, 688.0, 354.0);
            p.image(bmp, frame, 8.0, 1.0);
            p.stroke(frame, 8.0, 1.0, rgb(0xf4eee2).alpha(0.18));
        }

        // Bottom strip: High-magnification 3-theme fence titlebar & vector button comparison (y=850..1072).
        let strip = rect(12.0, 850.0, 1416.0, 222.0);
        p.fill(strip, 14.0, rgb(0x171513));
        p.stroke(strip, 14.0, 1.0, rgb(0xdfb368).alpha(0.36));
        let b_pill = rect(24.0, 858.0, 36.0, 20.0);
        p.fill(b_pill, 10.0, rgb(0xdfb368));
        p.text("特写", b_pill, Ui::style(11.0, 700, rgb(0x141210), Align::Center));
        p.text(
            "三主题分区标题栏与横条按钮高倍特写对比（微浮雕/玻璃底托 + 像素对齐圆头定制矢量图标 · 常态 / 悬停 / 激活）",
            rect(68.0, 857.0, 1180.0, 22.0),
            Ui::style(13.5, 650, rgb(0xf4eee2), Align::Left),
        );

        let themes: [(MaterialTheme, &str, &str, Color, Color); 3] = [
            (
                MaterialTheme::TranslucentFrost,
                "烟熏黑曜透玻璃（TranslucentFrost）",
                "#1C1B1A · #F4EEE2 · #DFB368（严格零蓝偏）",
                rgb(0x2b251e),
                rgb(0x181614),
            ),
            (
                MaterialTheme::MatteObsidian,
                "哑光黑曜石（MatteObsidian · 黑金）",
                "黑曜石微浮雕 · 香槟金高光与熔金点缀",
                rgb(0x1e222b),
                rgb(0x13161d),
            ),
            (
                MaterialTheme::PorcelainWhite,
                "陶瓷白（PorcelainWhite · 白金）",
                "温润陶瓷白浮雕 · 深石墨与香槟金点缀",
                rgb(0xf6f8fc),
                rgb(0xe3e8f0),
            ),
        ];

        let card_w = 456.0f32;
        for (ti, (theme, name, desc, bg0, bg1)) in themes.into_iter().enumerate() {
            let tx = 24.0 + ti as f32 * (card_w + 12.0);
            let ty = 886.0;
            let tc = rect(tx, ty, card_w, 176.0);
            p.fill_gradient(tc, 12.0, &[(0.0, bg0), (1.0, bg1)], false);
            let pal = crate::tactile3d::palette(theme);
            p.stroke(tc, 12.0, 1.0, pal.rim);

            // Theme label header.
            p.text(name, rect(tx + 12.0, ty + 8.0, card_w - 24.0, 19.0), Ui::style(13.0, 650, pal.text, Align::Left));
            p.text(desc, rect(tx + 12.0, ty + 27.0, card_w - 24.0, 16.0), Ui::style(10.8, 500, pal.dim, Align::Left));

            // Real titlebar strip preview (1:1 scale).
            let bar = rect(tx + 12.0, ty + 49.0, card_w - 24.0, 40.0);
            p.fill_gradient(bar, 12.0, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
            p.stroke(bar, 12.0, 1.0, pal.rim);
            p.text("自研产品 · Carey 生态", rect(bar.x + 12.0, bar.y, 200.0, bar.h), Ui::style(13.0, 600, pal.text, Align::Left));
            let hdr_btns = [
                (FenceBtnKind::Convert, FenceBtnState::Normal),
                (FenceBtnKind::LockPin { locked: false }, FenceBtnState::Normal),
                (FenceBtnKind::AddFolder, FenceBtnState::Normal),
                (FenceBtnKind::Settings, FenceBtnState::Hovered),
                (FenceBtnKind::Stow { stowed: false }, FenceBtnState::Normal),
            ];
            for (bi, (kind, state)) in hdr_btns.into_iter().enumerate() {
                let br = rect(bar.right() - 166.0 + bi as f32 * 32.0, bar.cy() - 14.0, 28.0, 28.0);
                draw_fence_button(p, br, theme, kind, state, 1.0);
            }

            // High-magnification 1.65× close-up row of all 6 vector icons + states.
            let zoom_specs: [(FenceBtnKind, FenceBtnState, &str); 6] = [
                (FenceBtnKind::Stow { stowed: false }, FenceBtnState::Normal, "收纳·常态"),
                (FenceBtnKind::Stow { stowed: true }, FenceBtnState::Hovered, "展开·悬停"),
                (FenceBtnKind::Settings, FenceBtnState::Normal, "设置·常态"),
                (FenceBtnKind::AddFolder, FenceBtnState::Hovered, "新建·悬停"),
                (FenceBtnKind::LockPin { locked: true }, FenceBtnState::Active, "锁定·激活"),
                (FenceBtnKind::Convert, FenceBtnState::Normal, "转换·常态"),
            ];
            let cell_w = (card_w - 24.0) / 6.0;
            for (zi, (kind, state, lbl)) in zoom_specs.into_iter().enumerate() {
                let zx = tx + 12.0 + zi as f32 * cell_w;
                let btn_r = rect(zx + (cell_w - 44.0) * 0.5, ty + 100.0, 44.0, 44.0);
                draw_fence_button(p, btn_r, theme, kind, state, 1.0);
                p.text(lbl, rect(zx, ty + 149.0, cell_w, 16.0), Ui::style(10.0, 500, pal.dim, Align::Center));
            }
        }
    })?;

    let out_path = std::path::Path::new(path);
    if let Some(parent) = out_path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    let pixels = Pixels { w, h, bgra };
    if out_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")) {
        if let Some(q) = quality_override {
            return os::image::save_jpg(out_path, &pixels, q);
        }
        // Automatically pick highest JPEG quality landing cleanly in the ~80–95 KB target band.
        for q in [0.84f32, 0.78, 0.72, 0.66, 0.60, 0.54, 0.48, 0.44, 0.40, 0.36, 0.32, 0.28] {
            os::image::save_jpg(out_path, &pixels, q)?;
            let len = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
            if len <= 95_000 {
                break;
            }
        }
        Ok(())
    } else {
        os::image::save_png(out_path, &pixels)
    }
}

/// 1440×900 before/after offscreen review on the real shadow_16x9.png wallpaper:
/// Left = legacy foggy blue TranslucentFrost; Right = upgraded Smoked Neutral Obsidian Glass.
fn smoked_glass_review(gfx: &Rc<Gfx>, st: &mut State, path: &str, wall_path: Option<&str>, quality: f32) -> Result<()> {
    use crate::tactile3d::{draw_sculpture, Sculpture::*};
    use smooth_compose::painter::Align;
    use smooth_core::config::{GlassPreset, IconStyle, MaterialMode, MaterialTheme};

    st.cfg.bar.material_mode = MaterialMode::Manual(MaterialTheme::TranslucentFrost);
    st.cfg.bar.icon_style = IconStyle::Tactile3D;
    st.cfg.bar.icon_size = 24.0;
    st.cfg.general.name = "".into();
    st.cfg.converter.ring_enabled = true;
    st.fence_undo_available = true;
    st.now = st.day.at(20 * 60 + 29);
    st.bin.count = 3;
    st.code = None;
    st.track = None;
    st.weather = None;
    st.battery = None;
    st.pal = crate::tactile3d::palette(MaterialTheme::TranslucentFrost);

    // Prepare realistic desktop fence zones matching Carey's workspace.
    let mut carey = crate::fences::new_zone("自研产品 · Carey 生态");
    carey.id = "carey".into();
    carey.width = 412.0;
    carey.height = 296.0;
    for p in [
        r"D:\Demo\26-12-方舟-CareyDesk",
        r"D:\Demo\26-12-方舟-CareyDock",
        r"D:\Demo\26-12-方舟-CareyClash",
        r"D:\Demo\26-12-方舟-CareyMD",
        r"D:\Demo\26-12-方舟-CareyFiles",
        r"D:\Demo\26-12-方舟-发布说明.md",
    ] {
        let is_dir = !p.ends_with(".md");
        carey.folder_paths.push(p.into());
        st.fence_dirs.insert(p.into(), is_dir);
        st.fence_meta.insert(p.into(), crate::fences::FenceEntryMeta { is_dir, modified: 1700000000 });
    }

    let mut film_bar = crate::fences::new_zone("IP 影视 · 白羊暗影分镜");
    film_bar.id = "film".into();
    film_bar.collapsed = true;
    film_bar.width = 412.0;

    st.cfg.fences.zones = vec![carey, film_bar];

    // Load icons for both Dock passes; keep 2 pinned apps active so the real right-side Dock fits cleanly inside 676px.
    let mut legacy_icons: Vec<String> = Vec::new();
    for (i, rank) in [5, 2, 2, 3, 4, 1, 0, 6].into_iter().enumerate() {
        if let Some(task) = st.tasks.get_mut(i) {
            task.pinned = i < 2;
            if i >= 2 {
                task.windows.clear();
            }
            st.cfg.bar.drawer_groups.insert(task.id.clone(), smooth_core::config::Bar::DEFAULT_GROUPS[rank].1.into());
            let key = if task.id == "Notes" { crate::careydesk::ICON_CROWN } else { &task.id };
            let bitmap = crate::icons::load(key).map(|px| Bitmap::new(px.w, px.h, px.bgra));
            st.icons.borrow_mut().insert(task.id.clone(), bitmap);
            if i < 4 {
                legacy_icons.push(task.id.clone());
            }
        }
    }
    st.tasks.truncate(2);
    st.cfg.bar.group_apps = false;

    // Load the real shadow_16x9.png wallpaper if provided or discoverable.
    let wall_bmp = wall_path
        .and_then(|p| os::image::load(p, 4096).ok())
        .or_else(|| {
            crate::backdrop::resolve(MaterialTheme::TranslucentFrost, false)
                .and_then(|p| os::image::load(&p.to_string_lossy(), 4096).ok())
        })
        .map(|px| Bitmap::new(px.w, px.h, px.bgra));

    // Legacy cold foggy-blue TranslucentFrost palette (pre-change reference for Left panel).
    let mut old_pal = Palette::new(true, rgb(0xbbeaff), 0.76);
    old_pal.preset = GlassPreset::LiquidGlassDark;
    old_pal.tint = (rgb(0x283950).alpha(0.74), rgb(0x152438).alpha(0.81));
    old_pal.rim = Color::WHITE.alpha(0.57);
    old_pal.text = Color::WHITE;
    old_pal.accent = rgb(0xbbeaff);
    old_pal.on_accent = rgb(0x101014);
    old_pal.dim = old_pal.text.mix(old_pal.tint.1, 0.16).alpha(1.0);
    old_pal.faint = old_pal.text.mix(old_pal.tint.1, 0.24).alpha(1.0);
    old_pal.solid = old_pal.tint.1.alpha(1.0);

    let new_pal = crate::tactile3d::palette(MaterialTheme::TranslucentFrost);
    let (w, h) = (1440u32, 900u32);
    let ctx = Ctx { apps: 5, monitor: 1, w: 1440.0, h: 900.0 };
    let sh = &gfx.shared;

    let legacy_relief = |p: &Painter, r: Rect, q: f32| {
        let (edge, hi, lo) = (rgb(0x9abedc).alpha(0.72), rgb(0x68829e).alpha(0.55), rgb(0x293951).alpha(0.55));
        p.fill_gradient(r, q, &[(0., hi), (0.58, hi.mix(lo, 0.68)), (1., lo)], false);
        p.stroke(r, q, 0.75, edge);
        p.line((r.x + q.min(r.w * 0.45), r.y + 0.8), (r.right() - q.min(r.w * 0.45), r.y + 0.8), 1., Color::WHITE.alpha(0.36));
    };
    let legacy_well = |p: &Painter, r: Rect| {
        let q = r.h.min(r.w) * 0.5;
        let (shadow, mid, bottom, lip) = (rgb(0x08152a), rgb(0x324766).alpha(0.64), rgb(0x6c94b6).alpha(0.64), rgb(0xcfedff));
        p.fill_gradient(r, q, &[(0., shadow), (0.56, mid), (1., lip)], false);
        let inset = (q * 0.064).max(0.85);
        p.fill_gradient(r.inset(inset, inset), q, &[(0., shadow.alpha(mid.a)), (0.28, mid), (0.72, mid.mix(bottom, 0.42)), (1., bottom)], false);
        p.arc(r.cx(), r.cy(), q - inset * 0.6, inset * 0.68, 0.34, 0.66, Color::WHITE.alpha(0.82));
        p.arc(r.cx(), r.cy(), q - inset * 1.7, inset * 0.45, 0.38, 0.54, rgb(0xa3ecff).alpha(0.82));
    };

    let bgra = gfx.offscreen(w, h, 1.0, |p| {
        // Draw real shadow_16x9.png wallpaper centered across the 1440×900 frame (cover, zero distortion).
        if let Some(wb) = &wall_bmp {
            let aspect = wb.w as f32 / wb.h.max(1) as f32;
            let draw_h = 900.0;
            let draw_w = draw_h * aspect;
            let draw_x = (1440.0 - draw_w) * 0.5;
            p.image(wb, rect(draw_x, 0.0, draw_w, draw_h), 0.0, 1.0);
        } else {
            p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x0c0b0a)), (0.5, rgb(0x1f1a14)), (1.0, rgb(0x0d0c0b))], true);
        }

        // Subtle top review header bar.
        p.fill(rect(0.0, 0.0, 1440.0, 48.0), 0.0, Color::BLACK.alpha(0.62));
        p.line((0.0, 48.0), (1440.0, 48.0), 1.0, Color::WHITE.alpha(0.16));
        p.line((720.0, 0.0), (720.0, 900.0), 1.5, rgb(0xf4eee2).alpha(0.32));

        // Left header badge (Before)
        let lb = rect(24.0, 12.0, 62.0, 24.0);
        p.fill(lb, 12.0, old_pal.accent.alpha(0.88));
        p.text("修改前", lb, Ui::style(12.0, 700, old_pal.on_accent, Align::Center));
        p.text("原冷雾霾蓝（Old Translucent Frost）  ·  #283950 / #BBEAFF", rect(96.0, 12.0, 600.0, 24.0), Ui::style(13.5, 650, Color::WHITE.alpha(0.92), Align::Left));

        // Right header badge (After)
        let rb = rect(744.0, 12.0, 62.0, 24.0);
        p.fill(rb, 12.0, new_pal.accent);
        p.text("修改后", rb, Ui::style(12.0, 700, new_pal.on_accent, Align::Center));
        p.text("烟熏黑曜透玻璃（Smoked Neutral Obsidian Glass）  ·  #1C1B1A / #DFB368", rect(816.0, 12.0, 610.0, 24.0), Ui::style(13.5, 650, Color::WHITE, Align::Left));

        let menu_what = What::Menu(Menu::Fence(1));
        let menu_sz = views::size(st, sh, ctx, &menu_what);

        // ═════════════════════════════════════════════════════════════════════════════
        // LEFT HALF: BEFORE (Legacy cold foggy-blue translucent-frost)
        // ═════════════════════════════════════════════════════════════════════════════
        let l_fence = rect(26.0, 70.0, 412.0, 294.0);
        draw_glass(p, old_pal, l_fence, 22.0);
        p.inner(l_fence, |p| {
            let mut ui = Ui::new(p, st, ctx);
            ui.c = old_pal;
            // Paint expanded fence with legacy cold-blue palette.
            let mut a = ui.p.area();
            let mut head = a.cut_top(crate::fences::HEADER).inset(8.0, 0.0);
            let stow_r = head.cut_right(32.0).center(28.0, 28.0);
            ui.p.fill(stow_r, 8.0, old_pal.track.alpha(0.42));
            crate::fences::draw_stow_icon(ui.p, stow_r, false, old_pal.text, old_pal.accent);
            ui.p.icon(g::SETTINGS, head.cut_right(32.0).center(32.0, 32.0), 15.0, old_pal.dim);
            ui.p.icon(g::ADD, head.cut_right(32.0).center(32.0, 32.0), 15.0, old_pal.dim);
            ui.p.icon(g::PIN, head.cut_right(32.0).center(32.0, 32.0), 15.0, old_pal.dim);
            ui.p.icon(g::PICTURE, head.cut_right(32.0).center(32.0, 32.0), 15.0, old_pal.dim);
            head.cut_left(6.0);
            ui.text(&st.cfg.fences.zones[0].title, head, 14.0, 600, old_pal.text);
            ui.p.line((a.x + 14.0, a.y), (a.right() - 14.0, a.y), 1.0, old_pal.track);
            let foot = a.cut_bottom(26.0).inset(14.0, 0.0);
            ui.text("6 项  ·  快捷方式", foot, 11.0, 400, old_pal.dim);
            let grid_a = a.inset(8.0, 2.0);
            let (cw, ch) = (grid_a.w / 3.0, grid_a.h / 2.0);
            let labels = ["26-12-方舟-\nCareyDesk", "26-12-方舟-\nCareyDock", "26-12-方舟-\nCareyClash", "26-12-方舟-\nCareyMD", "26-12-方舟-\nCareyFiles", "26-12-方舟-\n发布说明.md"];
            for (j, name) in labels.iter().enumerate() {
                let cell = rect(grid_a.x + (j % 3) as f32 * cw, grid_a.y + (j / 3) as f32 * ch, cw, ch);
                let badge = rect(cell.cx() - 16.0, cell.cy() - 36.0, 32.0, 32.0);
                ui.p.fill(badge, 8.0, old_pal.track);
                if j < 5 {
                    ui.p.icon(g::FOLDER, badge, 19.0, old_pal.accent);
                } else {
                    ui.center("MD", badge, 10.5, 650, old_pal.text);
                }
                let mut lines = name.lines();
                if let Some(l1) = lines.next() {
                    ui.center(l1, rect(cell.x + 4.0, badge.bottom() + 4.0, cw - 8.0, 17.0), 12.0, 500, old_pal.text);
                }
                if let Some(l2) = lines.next() {
                    ui.center(l2, rect(cell.x + 4.0, badge.bottom() + 21.0, cw - 8.0, 17.0), 12.0, 500, old_pal.text);
                }
            }
        });

        // Legacy minimized bar
        let l_bar = rect(26.0, 384.0, 412.0, crate::fences::STOW_HEIGHT);
        draw_glass(p, old_pal, l_bar, crate::fences::STOW_HEIGHT * 0.5);
        p.inner(l_bar, |p| {
            let mut ui = Ui::new(p, st, ctx);
            ui.c = old_pal;
            let expand_r = rect(l_bar.w - 36.0, l_bar.h * 0.5 - 14.0, 28.0, 28.0);
            ui.p.fill(expand_r, 8.0, old_pal.track.alpha(0.42));
            crate::fences::draw_stow_icon(ui.p, expand_r, true, old_pal.text, old_pal.accent);
            ui.text(&st.cfg.fences.zones[1].title, rect(14.0, 0.0, l_bar.w - 58.0, l_bar.h), 13.5, 600, old_pal.text);
        });

        // Legacy 3-group right-click menu
        let l_menu = rect(462.0, 148.0, menu_sz.0, menu_sz.1);
        draw_glass(p, old_pal, l_menu, views::radius(&menu_what, l_menu.h));
        p.inner(l_menu, |p| {
            let mut ui = Ui::new(p, st, ctx);
            ui.c = old_pal;
            views::menu::draw(&mut ui, &Menu::Fence(1));
        });

        // Legacy bottom floating Dock (exact pre-change cold-blue glass + relief + well + icy-blue inner arc)
        let l_dock = rect(26.0, 814.0, 668.0, views::bar::PILL_H);
        draw_glass(p, old_pal, l_dock, views::radius(&What::Island(Island::Apps), l_dock.h));
        p.inner(l_dock, |p| {
            let mut x = 10.0;
            for kind in [OrbitRingPearl, CubeMatrix3x3, StackedGlassDiscs, FacetedOctahedronGold] {
                let r = rect(x, 8.0, 38.0, 38.0);
                legacy_well(p, r);
                draw_sculpture(p, r.inset(1.0, 1.0), kind, 0.42, true);
                x += 42.0;
            }
            p.fill(rect(x + 5.0, 15.5, 1.0, 23.0), 0.0, old_pal.text.alpha(0.54));
            x += 12.0;
            for id in &legacy_icons {
                let r = rect(x, 8.0, 38.0, 38.0);
                let a = r.inset(2.0, 2.0);
                legacy_well(p, a);
                if let Some(bmp) = st.icon(id) {
                    let d = a.w * 0.72;
                    p.image_fit(&bmp, a.center(d, d), 1.0);
                } else {
                    letter(p, &old_pal, &st.app_name(id), a.center(24.0, 24.0));
                }
                x += 42.0;
            }
            p.fill(rect(x + 5.0, 15.5, 1.0, 23.0), 0.0, old_pal.text.alpha(0.54));
            x += 14.0;
            // Media pill + legacy icy-blue note icon
            let mp = rect(x, 10.0, 114.0, 34.0);
            legacy_well(p, rect(mp.x, mp.y + 1.0, 32.0, 32.0));
            draw_sculpture(p, rect(mp.x + 1.0, mp.y + 2.0, 30.0, 30.0), LavenderTrefoilKnot, 0.42, true);
            p.text("晚上好", rect(mp.x + 36.0, mp.y, 62.0, 34.0), Ui::style(13.0, 600, old_pal.text, Align::Left));
            let note = rect(mp.right() - 22.0, 14.0, 26.0, 26.0);
            legacy_relief(p, note, 13.0);
            p.icon('\u{E8D6}', note, 14.0, old_pal.accent);
            x += 126.0;
            // Status pills
            let st_fg = old_pal.accent.mix(old_pal.text, 0.60);
            let ime = rect(x, 14.0, 44.0, 26.0);
            legacy_relief(p, ime, 13.0);
            p.text("中 半", ime, Ui::style(12.0, 600, st_fg, Align::Center));
            x += 48.0;
            let net = rect(x, 14.0, 26.0, 26.0);
            legacy_well(p, net);
            p.icon(g::WIFI[4], net, 13.0, st_fg);
            x += 30.0;
            let snd = rect(x, 14.0, 26.0, 26.0);
            legacy_well(p, snd);
            p.icon(g::VOLUME[3], snd, 13.0, st_fg);
            x += 30.0;
            let clk = rect(x, 14.0, 82.0, 26.0);
            legacy_relief(p, clk, 13.0);
            p.text("周四 20:29", clk, Ui::style(12.0, 600, st_fg, Align::Center));
        });

        // ═════════════════════════════════════════════════════════════════════════════
        // RIGHT HALF: AFTER (Real production Smoked Neutral Obsidian Glass pipeline)
        // ═════════════════════════════════════════════════════════════════════════════
        let r_fence = rect(746.0, 70.0, 412.0, 294.0);
        draw_glass(p, new_pal, r_fence, 22.0);
        p.inner(r_fence, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), 0, None, 0.0, false));

        // Real minimized bar
        let r_bar = rect(746.0, 384.0, 412.0, crate::fences::STOW_HEIGHT);
        draw_glass(p, new_pal, r_bar, crate::fences::STOW_HEIGHT * 0.5);
        p.inner(r_bar, |p| crate::fences::draw_with_state(&mut Ui::new(p, st, ctx), 1, None, 0.0, false));

        // Real 3-group right-click menu (native smoked glass + menu::draw)
        let r_menu = rect(1182.0, 148.0, menu_sz.0, menu_sz.1);
        draw_glass(p, new_pal, r_menu, views::radius(&menu_what, r_menu.h));
        p.inner(r_menu, |p| {
            let mut ui = Ui::new(p, st, ctx);
            ui.c = new_pal;
            views::menu::draw(&mut ui, &Menu::Fence(1));
        });

        // Compact palette swatch bar on right side (above dock, clear of white-ram focal zone)
        let swatch_bar = rect(746.0, 750.0, 668.0, 42.0);
        draw_glass(p, new_pal, swatch_bar, 14.0);
        let chips = [
            ("烟熏底 #1C1B1A", rgb(0x1c1b1a)),
            ("深烟熏 #101010", rgb(0x101010)),
            ("铂银边 #F4EEE2", rgb(0xf4eee2)),
            ("玻璃槽 #222121", rgb(0x222121)),
            ("琥珀金 #DFB368", rgb(0xdfb368)),
        ];
        let chip_w = (swatch_bar.w - 24.0) / chips.len() as f32;
        for (i, (label, col)) in chips.iter().enumerate() {
            let cx = swatch_bar.x + 12.0 + i as f32 * chip_w;
            let dot = rect(cx + 4.0, swatch_bar.cy() - 7.0, 14.0, 14.0);
            p.fill(dot, 4.0, *col);
            p.stroke(dot, 4.0, 0.8, Color::WHITE.alpha(0.35));
            p.text(label, rect(cx + 22.0, swatch_bar.y, chip_w - 24.0, swatch_bar.h), Ui::style(11.0, 550, new_pal.text.alpha(0.90), Align::Left));
        }

        // Real production bottom floating Dock (tactile3d::palette(TranslucentFrost) + views::bar::draw)
        let dock_ctx = Ctx { apps: 2, monitor: 1, w: 676.0, h: 900.0 };
        let dock_w = views::size(st, sh, dock_ctx, &What::Island(Island::Apps)).0.min(676.0);
        let r_dock = rect(742.0 + (676.0 - dock_w) * 0.5, 814.0, dock_w, views::bar::PILL_H);
        draw_glass(p, new_pal, r_dock, views::radius(&What::Island(Island::Apps), r_dock.h));
        view(p, st, dock_ctx, &What::Island(Island::Apps), r_dock);
    })?;

    let out_path = std::path::Path::new(path);
    if let Some(parent) = out_path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    if out_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")) {
        os::image::save_jpg(out_path, &Pixels { w, h, bgra }, quality)
    } else {
        os::image::save_png(out_path, &Pixels { w, h, bgra })
    }
}

fn gallery(gfx: &Rc<Gfx>, st: &State, scale: f32, path: &str) -> Result<()> {
    use smooth_core::config::{DesktopWidgetKind::*, WidgetSize::*};
    let (w, h) = ((1104.0 * scale) as u32, (672.0 * scale) as u32);
    let bgra = gfx.offscreen(w, h, scale, |p| {
        let ctx = Ctx { apps: 0, monitor: 1, w: 1104.0, h: 672.0 };
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x304a70)), (0.54, rgb(0x685785)), (1.0, rgb(0xb46a7f))], true);
        for (kind, size, x, y) in [
            (Clock, Medium, 24.0, 24.0),
            (Weather, Medium, 24.0, 240.0),
            (PerfRings, Medium, 24.0, 456.0),
            (Music, Large, 336.0, 24.0),
            (Todo, Large, 336.0, 348.0),
            (Calendar, Large, 720.0, 24.0),
            (Countdown, Large, 720.0, 384.0),
        ] {
            let (w, h) = views::desktop_widgets::size(kind, size);
            let r = rect(x, y, w, h);
            glass(p, st, r, 22.0);
            p.inner(r, |p| views::desktop_widgets::draw(&mut Ui::new(p, st, ctx), kind, size));
        }
    })?;
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let combined = matches!(list, [What::Home, What::Island(Island::Pill)]);
    let (w, h) = match list.first() {
        _ if combined => {
            ctx.w = 1140.0;
            ctx.h = 1120.0;
            (ctx.w, ctx.h)
        }
        None => (1920.0, 130.0),
        Some(What::TopBar) => (ctx.w, 88.0),
        Some(What::Player { fullscreen: true }) => (ctx.w, ctx.h),
        Some(x @ What::Settings(_)) => {
            // Include all rows in the exported picture without changing the live viewport.
            let (width, height) = views::size(st, sh, ctx, x);
            let mut extra = 0.0;
            gfx.offscreen(width as u32, height as u32, 1.0, |p| {
                if let Some((viewport, content)) = view(p, st, ctx, x, p.area()).body {
                    extra = (content - viewport.h).max(0.0).ceil();
                }
            })?;
            (width + 80.0, height + extra + 80.0)
        }
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match if combined { None } else { list.first() } {
            None => {
                let all = layout::islands(st, sh, &mut ctx);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    draw_glass(p, if i == Island::Apps { crate::tactile3d::palette(st.material()) } else { st.pal }, r, views::radius(&what, r.h));
                    let out = view(p, st, ctx, &what, r);
                    if combined {
                        let clock = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Home))).unwrap();
                        let anchor = clock.r.offset(r.x, r.y);
                        let size = views::size(st, sh, ctx, &What::Home);
                        let panel = layout::popover(st, ctx, anchor, size);
                        glass(p, st, panel, views::radius(&What::Home, panel.h));
                        view(p, st, ctx, &What::Home, panel);
                    }
                }
            }
            Some(x @ What::Player { fullscreen: true }) => {
                let r = p.area();
                glass(p, st, r, 0.0);
                view(p, st, ctx, x, r);
            }
            Some(What::TopBar) => {
                let r = rect(0.0, 0.0, ctx.w, views::topbar::HEIGHT);
                glass(p, st, r, 0.0);
                view(p, st, ctx, &What::TopBar, r);
                let island = What::TopIsland(st.cfg.top_bar.island_style);
                let r = views::topbar::island_rect(st, ctx.w);
                glass(p, st, r, views::radius(&island, r.h));
                view(p, st, ctx, &island, r);
            }
            Some(x) => {
                let y = if matches!(x, What::TopIsland(smooth_core::config::IslandStyle::Notch)) { -views::topbar::NOTCH_RADIUS } else { 40.0 };
                let r = rect(40.0, y, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
pub(crate) fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, polish: false, accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::with_preset(dark, st.accent, st.cfg.look.tint, st.cfg.look.preset);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        rate: 1.,
        stopped: false,
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), own: vec![] };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_layer_only_schedules_visible_motion() -> Result<()> {
        use crate::surface::{Cx, Place, Surface};
        use smooth_compose::{parts::Lens, Backdrop, GlassStyle};
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        let gfx = Gfx::new()?;
        let lens = Lens::new(&gfx)?;
        let mut st = demo(true, None, None);
        st.track = None;
        st.code = None;
        let mut ctx = Ctx { apps: 0, monitor: 1, w: 1600., h: 900. };
        let r = layout::islands(&st, &gfx.shared, &mut ctx)[0].1;
        let style = GlassStyle::new(&gfx, Backdrop::Solid, 1., 1.)?;
        let what = What::Island(Island::Apps);
        let mut dock = {
            let cx = Cx { gfx: &gfx, st: &st, ctx, scale: 1., motion: Default::default(), lens: &lens };
            let mut dock = Surface::new(&cx, &style, (ctx.w, ctx.h), &what, r, (0.5, 1.))?;
            let start = Instant::now();
            assert!(dock.page.animate(start).is_none());
            let drawer = dock.page.out.spots.iter().position(|s| matches!(s.act, Act::Drawer)).unwrap();
            dock.page.hover(&cx, Some(Place::Chrome(drawer)))?;
            let next = dock.page.animate(start).unwrap();
            assert_eq!(next - start, Duration::from_nanos(16_666_667));
            dock.page.hover(&cx, None)?;
            for tick in 1..=48 {
                dock.page.animate(start + Duration::from_millis(tick * 20));
            }
            assert!(dock.page.animate(start + Duration::from_secs(1)).is_none());
            dock
        };
        st.sync.busy = true;
        let mut cx = Cx { gfx: &gfx, st: &st, ctx, scale: 1., motion: Default::default(), lens: &lens };
        dock.redo(&cx, &style)?;
        assert!(dock.page.animate(Instant::now()).is_some());
        cx.motion.reduced = true;
        dock.redo(&cx, &style)?;
        assert!(dock.page.animate(Instant::now()).is_none());
        Ok(())
    }

    #[test]
    fn classified_dock_hit_boxes_and_anchors() -> Result<()> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let mut st = demo(true, None, None);
        let mut ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
        // Empty groups, reversed categories, manual override and a pin/run boundary in the same category.
        st.tasks = ["WPS", "ChatGPT", "Excel", "Gemini", "T3", "Chrome"].into_iter().enumerate().map(|(i, id)| Task { id: id.into(), pinned: i < 4, ..Default::default() }).collect();
        // An otherwise empty media group contributes no extra rules or gaps.
        st.tasks.extend(["网易云音乐", "com.soda.music", "Life115.exe", "百度网盘", "Google Drive"].map(|id| Task { id: id.into(), pinned: true, ..Default::default() }));
        st.cfg.bar.drawer_groups.insert("Chrome".into(), "办公与文档".into());
        let old = "old-pin";
        st.apps.push(os::apps::App { id: old.into(), name: "代理".into(), target: r"X:\Apps\CareyClash.exe".into(), ..Default::default() });
        st.cfg.bar.pins = Some(vec![old.into(), "CareyClash".into()]);
        let running = "unknown-window";
        st.owner.insert(904, running.into());
        st.wins.push(os::wins::Win { hwnd: 904, title: "CareyClash".into(), aumid: String::new(), exe: "CareyClash.exe".into(), pid: 901, minimized: false, monitor: 1 });
        st.tasks.extend(smooth_core::tasks::arrange(&mut vec![], st.pins(), &[(904, running.into())], &[]));
        assert!(crate::drawer::identity(&st, old).is_some());
        assert_eq!(crate::careydesk::find_careyclash_app_id(&st).as_deref(), Some(old));
        let mut tray = os::tray::Icon::default();
        tray.pin_key = "example".into();
        tray.tip = "后台应用".into();
        tray.image = Some(os::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.cfg.bar.tray_pins = vec![tray.pin_key.clone(), "careyclash".into()];
        st.tray = vec![tray.clone(), tray];
        st.tray[1].pin_key = "careyclash".into();
        for grouped in [true, false] {
            st.cfg.bar.group_apps = grouped;
            let bar = layout::islands(&st, &gfx.shared, &mut ctx)[0].1;
            st.ime.cn_punct ^= true;
            assert_eq!(bar, layout::islands(&st, &gfx.shared, &mut ctx)[0].1);
            for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 2.5, 2.75, 3.] {
                gfx.offscreen((bar.w * scale).ceil() as u32, (bar.h * scale).ceil() as u32, scale, |p| {
                    let out = view(p, &st, ctx, &What::Island(Island::Apps), p.area());
                    assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Tray(_))).count(), 1);
                    assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::CareyClash)).count(), 1);
                    for spot in &out.spots {
                        let tip = spot.tip.as_deref().unwrap();
                        assert!(tip.lines().count() >= 3, "{tip}");
                        assert!(tip.contains("\n左键点击：") && tip.contains("\n右键点击："));
                        if matches!(spot.act, Act::App(_)) {
                            assert!(tip.contains("打开、前置或再次点击最小化") && tip.contains("开关未读红点"));
                        }
                    }
                    let buttons: Vec<_> = out.spots.iter().filter(|s| s.drag.is_some()).collect();
                    let ids = buttons.iter().map(|s| s.drag.as_deref().unwrap()).collect::<Vec<_>>();
                    assert_eq!(ids, if grouped { ["T3", "Gemini", "ChatGPT", "WPS", "Excel", "Chrome"] } else { ["WPS", "ChatGPT", "Excel", "Gemini", "T3", "Chrome"] });
                    assert_eq!(out.group_rules.len(), 2 * usize::from(grouped));
                    if grouped {
                        let line = out.group_rules[0];
                        let midpoint = (buttons[2].r.cx() + buttons[3].r.cx()) / 2.;
                        assert!((line.cx() - midpoint).abs() * scale < 0.001);
                        assert!((line.w * scale - 1.).abs() < 0.001);
                    }
                    let pitch = buttons[1].r.cx() - buttons[0].r.cx();
                    if scale == 2. {
                        assert_eq!(pitch * scale, 92.);
                    }
                    for (index, button) in buttons.iter().enumerate() {
                        let sprite = out.sprites.iter().find(|s| s.key == ids[index]).unwrap();
                        assert!(button.r.contains(sprite.r.cx(), sprite.r.cy()));
                        assert_eq!(button.r.cx(), sprite.r.cx());
                        assert!(button.tip.is_some());
                        let pop = layout::popover(&st, ctx, button.r.offset(bar.x, bar.y), (240., 300.));
                        assert!((pop.cx() - bar.x - sprite.r.cx()).abs() < 0.001 && pop.bottom() < bar.y);
                        if index > 0 {
                            let gap = button.r.cx() - buttons[index - 1].r.cx() - views::bar::icon_width(&st);
                            assert!((gap - 12.).abs() < 0.001);
                            assert!((button.r.cx() - buttons[index - 1].r.cx() - pitch).abs() * scale <= 0.5);
                            let x = (buttons[index - 1].r.right() + button.r.x) / 2.;
                            assert!(!buttons.iter().any(|s| s.r.contains(x, button.r.cy())));
                        }
                    }
                })?;
            }
        }
        Ok(())
    }

    #[test]
    fn bottom_alerts_without_top_island() {
        for (name, expected) in [("pill-code", Pill::Code), ("pill-toast", Pill::Toast), ("pill-timer", Pill::Timer), ("pill-agent", Pill::Agents)] {
            let mut st = demo(true, None, None);
            pick(&mut st, name).unwrap();
            assert!(!st.cfg.top_bar.enabled);
            assert_eq!(st.pill(), expected);
        }
    }

    #[test]
    fn drawer_and_dialog_hit_regions() -> Result<()> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 540. };
        // A missing drive may open a confirmation only. No installer runs in this test.
        for material in smooth_core::config::MaterialTheme::ALL {
            let mut st = demo(false, None, None);
            st.cfg.bar.material_mode = smooth_core::config::MaterialMode::Manual(*material);
            st.pal = crate::tactile3d::palette(*material);
            let menu = What::Menu(Menu::Cloud);
            let mut missing = None;
            for scale in [1., 2., 3.] {
                let ctx = Ctx { w: 3840. / scale, h: 2160. / scale, ..ctx };
                let from = rect(610., 480., 32., 32.);
                let frame = layout::popover(&st, ctx, from, views::size(&st, &gfx.shared, ctx, &menu));
                assert_eq!(frame.cx(), from.cx());
                gfx.offscreen((frame.w * scale) as u32, (frame.h * scale) as u32, scale, |p| {
                    let out = view(p, &st, ctx, &menu, p.area());
                    assert_eq!(out.spots.len(), 13);
                    assert!(out.spots.iter().all(|s| s.r.bottom() <= frame.h && matches!(s.act, Act::Open(What::Menu(Menu::InstallCatalogApp(_))))));
                    missing = out.spots.iter().find_map(|s| match s.act {
                        Act::Open(What::Menu(Menu::InstallCatalogApp(i))) if s.label == "Dropbox" => Some(i),
                        _ => None,
                    });
                })?;
            }
            let index = missing.unwrap();
            let confirm = What::Menu(Menu::InstallCatalogApp(index));
            gfx.offscreen(334, 172, 1., |p| {
                let out = view(p, &st, ctx, &confirm, p.area());
                assert!(out.spots.iter().any(|s| s.label == "是，自动安装" && matches!(s.act, Act::InstallCatalogApp(i) if i == index)));
                assert!(out.spots.iter().any(|s| s.label == "取消" && matches!(s.act, Act::None)));
            })?;
            st.picker.paths[index] = Some("Dropbox.exe".into());
            gfx.offscreen(288, 607, 1., |p| {
                let out = view(p, &st, ctx, &menu, p.area());
                assert!(matches!(out.spots[0].act, Act::SelectCatalogApp(i) if i == index));
            })?;
        }
        for name in ["drawer", "layout-editor", "layout-menu", "badge-menu", "shutdown-picker", "shutdown-hours", "shutdown-minutes", "shutdown-warning"] {
            let mut st = demo(true, None, None);
            let page = pick(&mut st, name).unwrap().remove(0);
            let natural = views::size(&st, &gfx.shared, ctx, &page);
            let fitted = layout::popover(&st, ctx, rect(610., 480., 32., 32.), natural);
            gfx.offscreen(fitted.w as u32, fitted.h as u32, 1., |p| {
                let mut out = view(p, &st, ctx, &page, p.area());
                let mut width = fitted.w;
                let mut height = fitted.h;
                if let Some((a, h)) = out.body {
                    assert!(h > a.h);
                    width = a.w;
                    height = h;
                    p.inner(rect(0., 0., a.w, h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::body(&mut ui, &page);
                        out = ui.out;
                    });
                }
                assert!(out.spots.iter().all(|s| s.r.x >= 0. && s.r.y >= 0. && s.r.right() <= width + 0.01 && s.r.bottom() <= height + 0.01), "{name}");
                if name == "drawer" {
                    let locked = ["汽水音乐", "网易云音乐", "Google Drive", "115生活", "百度网盘"];
                    assert_eq!(out.spots.len(), 2 * st.apps.len() - locked.len());
                    let hit = |x, y| out.spots.iter().rev().find(|s| s.r.contains(x, y)).unwrap();
                    for app in &st.apps {
                        let tile = out.spots.iter().find(|s| matches!(&s.act, Act::Launch(id) if id == &app.id)).unwrap();
                        assert!(matches!(hit(tile.r.cx(), tile.r.cy()).act, Act::Launch(_)));
                        let corner = hit(tile.r.x + 9., tile.r.y + 9.);
                        if locked.contains(&app.id.as_str()) {
                            assert!(matches!(&corner.act, Act::Launch(id) if id == &app.id));
                        } else {
                            assert_eq!(corner.r, rect(tile.r.x, tile.r.y, 18., 18.));
                            assert!(matches!(&corner.act, Act::Pin(id) | Act::Unpin(id) if id == &app.id));
                        }
                    }
                } else if name == "badge-menu" {
                    assert!(out.spots.iter().any(|s| s.label == "显示此应用未读角标"));
                } else if name == "shutdown-minutes" || name == "shutdown-hours" {
                    assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Energy(crate::energy::Action::Set(_, _)))).count(), if name == "shutdown-hours" { 25 } else { 60 });
                }
            })?;
        }
        Ok(())
    }

    #[test]
    fn bottom_home_and_menu_have_unique_reachable_actions() -> Result<()> {
        use crate::tactile3d::{Content, Tile, CAPTION_GAP, CAPTION_MARK};
        use smooth_core::config::{MaterialMode, MaterialTheme::*};
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let mut st = demo(true, None, None);
        pick(&mut st, "home").unwrap();
        st.files_available = true;
        st.now = st.day.at(9 * 60);
        for step in 0..=8 {
            let scale = 1.0 + step as f32 * 0.25;
            let material = [MatteObsidian, PorcelainWhite, TranslucentFrost][step % 3];
            st.battery = (step % 3 != 0).then_some(os::power::Battery { percent: 58, charging: step % 3 == 1, plugged: step % 3 == 1, saver: false, minutes: None });
            st.cfg.bar.material_mode = MaterialMode::Manual(material);
            let name = ["五字测试名", "小朋友", "示例用户", "小明"][step % 4];
            if step % 2 == 0 {
                st.field = None;
                st.cfg.general.name = name.into();
            } else {
                st.field = Some(Field::Name);
                st.drafts.insert(Field::Name, TextBox::new(name));
            }
            let expected = format!("早上好，{name}");
            let mut ctx = Ctx { apps: 0, monitor: 1, w: 1920.0 / scale, h: 1080.0 / scale };
            let mut idle = vec![];
            for playing in [false, true] {
                st.track.as_mut().unwrap().playing = playing;
                let row = layout::islands(&st, &gfx.shared, &mut ctx);
                assert_eq!(row.len(), 1);
                let (w, h) = (row[0].1.w, row[0].1.h);
                gfx.offscreen((w * scale).ceil() as u32, (h * scale).ceil() as u32, scale, |p| {
                    let out = view(p, &st, ctx, &What::Island(Island::Apps), rect(0.0, 0.0, w, h));
                    for spot in &out.spots {
                        let tip = spot.tip.as_ref().unwrap_or_else(|| panic!("no tooltip for {}", spot.label));
                        let lines: Vec<_> = tip.lines().collect();
                        assert!(lines.len() >= 3, "{tip}");
                        assert!(!lines[0].is_empty());
                        assert!(lines[1].starts_with("左键点击：") && lines[2].starts_with("右键点击："));
                        let expected = match &spot.alt {
                            Act::Open(What::Menu(Menu::Bar | Menu::Music)) => "CareyDesk 菜单",
                            Act::Open(What::Menu(Menu::Clash)) => "完全退出 CareyClash",
                            Act::Open(What::Menu(Menu::App(_))) => "调整分类",
                            Act::Open(What::Menu(Menu::Cloud)) => "刷新云盘列表",
                            Act::Open(What::Menu(Menu::Bin)) => "清空回收站",
                            Act::Open(What::Menu(Menu::Files)) => "系统资源管理器",
                            Act::Open(What::Menu(Menu::Layout)) => "记住当前屏幕布局",
                            Act::Url(url) if url == "ms-settings:powersleep" => "电源与电池设置",
                            Act::TrayMenu(_) => "托盘菜单",
                            _ => panic!("unexpected binding for {}", spot.label),
                        };
                        assert!(lines[2].contains(expected), "{tip}");
                        let size = views::size(&st, &gfx.shared, ctx, &What::Tip(tip.clone()));
                        let trigger = spot.r.offset(row[0].1.x, row[0].1.y);
                        let popup = layout::popover(&st, ctx, trigger, size);
                        assert!(popup.h >= size.1 - 0.01 && popup.bottom() < row[0].1.y);
                        assert!(popup.x >= 8. && popup.right() <= ctx.w - 7.99);
                        assert!((popup.cx() - trigger.cx().clamp(8. + popup.w / 2., ctx.w - 8. - popup.w / 2.)).abs() * scale < 0.001);
                    }
                    let slots: Vec<_> = out.spots.iter().filter(|s| !matches!(s.act, Act::Media(_) | Act::Open(What::Menu(Menu::Players)))).collect();
                    let k = slots.iter().position(|s| matches!(s.act, Act::CareyClash)).unwrap();
                    assert!(matches!(slots[k - 3].act, Act::Toggle(What::Quick(Quick::Main))));
                    assert!(matches!(slots[k - 2].act, Act::Toggle(What::Widget(Island::DeskIme))));
                    assert!(matches!(slots[k + 2].act, Act::Toggle(What::Home)));
                    assert!(matches!(slots[k + 3].act, Act::ReturnDesktop));
                    assert!(matches!(slots[k - 1].act, Act::Toggle(What::Quick(Quick::Wifi))));
                    assert!(matches!(slots[k + 1].act, Act::Toggle(What::Quick(Quick::Sound))));
                    assert!(matches!(slots[k].alt, Act::Open(What::Menu(Menu::Clash))));
                    assert_eq!(slots[k].tip.as_deref(), Some("CareyClash 代理\n左键点击：在图标正上方打开或收起 CareyClash 界面\n右键点击：打开快捷菜单或完全退出 CareyClash"));
                    let icon = out.clash_icon.unwrap();
                    assert!((icon.cx() - slots[k].r.cx()).abs() * scale < 0.001);
                    let [net, clash, sound] = [k - 1, k, k + 1].map(|i| crate::surface::px(slots[i].r, scale));
                    assert!(net.right() <= clash.x && clash.right() <= sound.x);
                    assert_eq!(net.cy(), clash.cy());
                    assert_eq!(clash.cy(), sound.cy());
                    let menu = What::Menu(Menu::Clash);
                    let from = slots[k].r.offset(row[0].1.x, row[0].1.y);
                    let popup = layout::popover(&st, ctx, from, views::size(&st, &gfx.shared, ctx, &menu));
                    assert!((popup.cx() - from.cx()).abs() < 0.01 && popup.bottom() < row[0].1.y);
                    let coords: Vec<_> = slots.iter().map(|s| s.r).collect();
                    assert!(matches!(slots[0].act, Act::Music | Act::Toggle(What::Player { fullscreen: false })));
                    assert!(matches!(slots[1].act, Act::Drawer));
                    let note = out.spots.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::Players)))).unwrap();
                    assert!(note.tip.as_ref().unwrap().starts_with("切换默认音乐播放器\n"));
                    assert!(note.r.x >= coords[0].right() && note.r.right() < coords[1].x);
                    assert_eq!(coords[1].x - coords[0].right(), 41.);
                    let battery = slots.iter().find(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Power))));
                    assert_eq!(battery.is_some(), st.battery.is_some());
                    if let Some(spot) = battery {
                        assert_eq!(spot.tip.as_ref().unwrap().lines().count(), 3);
                        assert!(spot.tip.as_ref().unwrap().contains(if step % 3 == 1 { "58% · 正在充电" } else { "58% · 使用电池" }));
                        assert!(matches!(&spot.alt, Act::Url(url) if url == "ms-settings:powersleep"));
                    }
                    assert!(matches!(slots[2].act, Act::Arrange(crate::arrange::Action::Toggle)));
                    assert!(matches!(slots[3].act, Act::Toggle(What::Search)));
                    assert!(matches!(slots[4].act, Act::Files) && matches!(slots[4].alt, Act::Open(What::Menu(Menu::Files))));
                    assert!(matches!(slots[5].act, Act::Open(What::Menu(Menu::Cloud))));
                    assert!(matches!(slots[6].alt, Act::Open(What::Menu(Menu::Bin))));
                    assert!(coords[..7].windows(2).all(|r| r[0].right() < r[1].x));
                    assert!(matches!(slots.last().unwrap().act, Act::ReturnDesktop));
                    assert!(slots.last().unwrap().tip.as_deref().unwrap().starts_with("回桌面 (Alt + `)\n左键点击："));
                    for trigger in &slots {
                        if let Act::Toggle(page) = &trigger.act {
                            let from = trigger.r.offset(row[0].1.x, row[0].1.y);
                            let size = views::size(&st, &gfx.shared, ctx, page);
                            let popup = layout::popover(&st, ctx, from, size);
                            assert_eq!(popup.bottom(), row[0].1.y - 10.0);
                            assert!((popup.cx() - from.cx().clamp(8.0 + popup.w / 2.0, ctx.w - 8.0 - popup.w / 2.0)).abs() * scale < 0.001);
                        }
                    }
                    assert!(slots.iter().any(|s| matches!(s.act, Act::Toggle(What::Home))));
                    assert!(coords.iter().all(|r| r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h), "{coords:?}, {w}");
                    if !playing {
                        assert_eq!(slots[0].label, expected);
                        let sprite = out.sprites.iter().find(|s| s.key == "dock:caption").unwrap();
                        let Drawn::Tactile(Tile(m, Content::Caption { text, size, .. })) = &sprite.draw else { panic!("missing greeting") };
                        assert_eq!((*m, text), (material, &expected));
                        assert!(sprite.r.x >= coords[0].x && sprite.r.right() <= coords[0].right());
                        assert!(p.measure(text, *size, 600) + CAPTION_MARK + CAPTION_GAP <= sprite.r.w);
                        idle = coords;
                        return;
                    }
                    assert_eq!((coords[0].w, coords[0].h), (idle[0].w, idle[0].h));
                    assert_eq!(coords, idle);
                    let controls: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Media(_))).collect();
                    assert_eq!(controls.len(), 4);
                    assert!(controls.iter().all(|s| s.r.x >= coords[0].x && s.r.right() <= coords[0].right() && s.r.bottom() <= h));
                })?;
            }
            // A short desktop still presents all seven decisions on one vertical canvas.
            let short = Ctx { h: 240.0, ..ctx };
            let menu = What::Menu(Menu::Music);
            let natural = views::size(&st, &gfx.shared, short, &menu);
            let fitted = layout::popover(&st, short, rect(40.0, 0.0, 24.0, 24.0), natural);
            gfx.offscreen(fitted.w as u32, fitted.h as u32, 1.0, |p| {
                let out = view(p, &st, short, &menu, p.area());
                assert_eq!(out.body, Some((p.area(), natural.1)));
                p.inner(rect(0.0, 0.0, fitted.w, natural.1), |p| {
                    let mut ui = Ui::new(p, &st, short);
                    views::body(&mut ui, &menu);
                    assert_eq!(ui.out.spots.len(), 7);
                    assert!(ui.out.spots.last().unwrap().r.bottom() > fitted.h);
                    assert!(ui.out.body.is_none());
                });
            })?;
            for page in [What::Home, What::Menu(Menu::Music), What::Menu(Menu::Files), What::Menu(Menu::Bin)] {
                let size = views::size(&st, &gfx.shared, ctx, &page);
                let r = layout::popover(&st, ctx, rect(350.0, 0.0, 32.0, 32.0), size);
                gfx.offscreen(r.w as u32, r.h as u32, 1.0, |p| {
                    let out = view(p, &st, ctx, &page, p.area());
                    assert!(out.spots.iter().all(|s| s.r.x >= 0.0 && s.r.y >= 0.0 && s.r.right() <= r.w + 0.01 && s.r.bottom() <= r.h + 0.01), "{page:?}");
                    match page {
                        What::Home => {
                            assert_eq!(out.body.is_some(), size.1 > r.h);
                            let mut out = out;
                            if let Some((area, total)) = out.body {
                                assert_eq!(area, p.area());
                                assert_eq!(total, size.1);
                                p.inner(rect(0.0, 0.0, area.w, total), |p| {
                                    let mut ui = Ui::new(p, &st, ctx);
                                    views::body(&mut ui, &page);
                                    out = ui.out;
                                });
                            }
                            assert!(out.body.is_none());
                            assert!(matches!(&out.spots[0].act, Act::Url(u) if u=="ms-settings:signinoptions"));
                            assert_eq!(out.spots[0].tip.as_deref(), Some("打开账户登录选项"));
                            assert_eq!(out.spots[0].label, expected);
                            let title = out.sprites.iter().find(|s| s.key == "greeting").unwrap();
                            assert!(matches!(&title.draw, Drawn::Tactile(Tile(m, Content::Greeting(t))) if *m == material && t == &expected));
                            assert!(p.measure(&expected, 16., 600) <= title.r.w);
                            let power = &out.spots[10..14];
                            assert!(power.iter().all(|s| matches!(s.act, Act::Energy(_)) && s.r.bottom() <= size.1));
                            assert!(power.windows(2).all(|s| s[0].r.right() < s[1].r.x));
                            let tools = &out.spots[1..10];
                            assert_eq!(
                                tools.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(),
                                ["任务管理", "视频下载", "计算器", "计时", "倒计时", "PowerShell", "终端", "System 设置", "CareyDesk 设置"]
                            );
                            assert!(tools[..6].iter().zip(&tools[3..]).all(|(a, b)| a.r.x == b.r.x && a.r.w == b.r.w && a.r.bottom() < b.r.y));
                            assert!(!out.spots.iter().any(|s| matches!(s.act, Act::DiskAnalyzer | Act::DiskCleaner | Act::Open(What::Convert | What::Search | What::Player { .. }))));
                            let copies = out.spots.iter().filter(|s| matches!(s.act, Act::StashCopy(_))).count();
                            assert_eq!(copies, 10);
                            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::StashPin(_))).count(), 10);
                            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::StashDelete(_))).count(), 10);
                            assert!(matches!(out.spots.last().unwrap().act, Act::StashClear));
                            assert!(out.spots.iter().all(|s| s.r.bottom() <= size.1));
                        }
                        What::Menu(Menu::Music) => {
                            assert_eq!(out.spots.len(), 7);
                            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Material)))));
                            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::ConfirmUninstall))));
                            assert!(!out.spots.iter().any(|s| matches!(s.act, Act::ConfirmRemoval)));
                        }
                        What::Menu(Menu::Files) => assert!(matches!(out.spots[0].act, Act::Files) && matches!(out.spots[2].act, Act::DiskAnalyzer) && matches!(out.spots[3].act, Act::DiskCleaner)),
                        What::Menu(Menu::Bin) => assert!(matches!(out.spots[1].act, Act::EmptyBin)),
                        _ => unreachable!(),
                    }
                })?;
            }
        }
        Ok(())
    }

    #[test]
    fn player_and_scrollable_settings_expose_their_controls() -> Result<()> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let mut st = demo(true, None, None);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1280.0, h: 720.0 };
        st.files_available = true;
        st.photo_available = true;
        for name in ["top-menu", "widget-disk", "widget-cpu", "widget-memory"] {
            let page = pick(&mut st, name).unwrap().remove(0);
            let (w, h) = views::size(&st, &gfx.shared, ctx, &page);
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let out = view(p, &st, ctx, &page, p.area());
                for act in [Act::TaskManager, Act::DiskAnalyzer, Act::DiskCleaner] {
                    let expected = !matches!(act, Act::DiskCleaner) || name == "widget-disk";
                    assert_eq!(out.spots.iter().filter(|s| std::mem::discriminant(&s.act) == std::mem::discriminant(&act)).count(), usize::from(expected), "{name}");
                }
            })?;
        }
        for name in [
            "player-vinyl",
            "player-cover",
            "player-full",
            "settings-topbar",
            "settings-player",
            "settings-widgets",
            "settings-look",
            "settings-bar",
            "settings-search",
            "settings-tools",
            "settings-sync",
            "confirm-uninstall",
            "about",
        ] {
            let page = pick(&mut st, name).unwrap().remove(0);
            let (w, h) = views::size(&st, &gfx.shared, ctx, &page);
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let out = view(p, &st, ctx, &page, p.area());
                assert!(out.spots.iter().all(|s| s.r.x >= 0.0 && s.r.y >= 0.0 && s.r.right() <= w + 0.01 && s.r.bottom() <= h + 0.01), "{name}");
                if matches!(page, What::ConfirmUninstall) {
                    assert!(!st.uninstall_data);
                    assert!(out.spots.iter().any(|s| matches!(s.act, Act::ToggleUninstallData)));
                    assert!(out.spots.iter().any(|s| matches!(s.act, Act::ConfirmRemoval)));
                    assert!(out.spots.iter().any(|s| matches!(s.act, Act::Close)));
                } else if matches!(page, What::Player { .. }) {
                    for slide in [Slide::Seek, Slide::Volume] {
                        assert!(out.spots.iter().any(|s| matches!(&s.act,Act::Slide(v) if *v==slide)));
                    }
                    assert!(out.spots.iter().any(|s| matches!(s.act, Act::ImportQishuiShare)));
                    assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::LyricsOffset(_))).count(), 3);
                } else {
                    let (area, total) = out.body.unwrap();
                    assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Open(What::Settings(_)))).count(), Page::ALL.len());
                    p.inner(rect(0.0, 0.0, area.w, total), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::body(&mut ui, &page);
                        let buttons = &ui.out.spots;
                        assert!(buttons.iter().all(|s| s.r.bottom() <= total && s.r.right() <= area.w + 0.01), "{name}");
                        match page {
                            What::Settings(Page::Player) => assert!(buttons.iter().any(|s| matches!(s.act, Act::Submit(Field::QishuiShare)))),
                            What::Settings(Page::Widgets) => assert!(buttons.iter().any(|s| matches!(s.act, Act::Submit(Field::CountdownDate)))),
                            What::Settings(Page::Sync) => {
                                use crate::sync::Command;
                                for command in [Command::ConfirmPass, Command::Backup, Command::Restore, Command::Toggle, Command::Reveal, Command::Save] {
                                    assert!(buttons.iter().any(|s| matches!(s.act, Act::Sync(c) if c==command)));
                                }
                                assert_eq!(buttons.iter().filter(|s| matches!(s.act, Act::Sync(Command::Select(_)))).count(), 3);
                                assert_eq!(buttons.iter().filter(|s| matches!(s.act, Act::Field(f) if f.secret())).count(), 2);
                                let pass_field = buttons.iter().find(|s| matches!(s.act, Act::Field(Field::SyncPass))).unwrap();
                                let reveal_btn = buttons.iter().find(|s| matches!(s.act, Act::Sync(Command::Reveal))).unwrap();
                                let confirm_btn = buttons.iter().find(|s| matches!(s.act, Act::Sync(Command::ConfirmPass))).unwrap();
                                assert_eq!(pass_field.role, Role::Field);
                                assert_eq!(pass_field.detail, "同步口令");
                                assert_eq!(reveal_btn.role, Role::Button);
                                assert_eq!(confirm_btn.role, Role::Button);
                                assert_eq!(confirm_btn.label, "确认");
                                assert_eq!(confirm_btn.detail, "确认同步口令");
                                assert!(pass_field.r.x >= 0.0 && pass_field.r.right() + 4.0 <= reveal_btn.r.x);
                                assert!(reveal_btn.r.right() + 4.0 <= confirm_btn.r.x && confirm_btn.r.right() <= area.w + 0.01);
                                assert!((pass_field.r.cy() - reveal_btn.r.cy()).abs() < 0.5 && (reveal_btn.r.cy() - confirm_btn.r.cy()).abs() < 0.5);
                            }
                            What::Settings(Page::Tools) => {
                                assert_eq!(buttons.iter().filter(|s| matches!(s.act, Act::Set(_))).count(), 7);
                                let mut cfg = st.cfg.clone();
                                assert!(!cfg.tools.use_argus);
                                assert!(buttons.iter().any(|s| if let Act::Set(f) = &s.act {
                                    f(&mut cfg);
                                    cfg.tools.use_argus
                                } else {
                                    false
                                }));
                                for action in [Act::Files, Act::TaskManager, Act::DiskAnalyzer, Act::DiskCleaner, Act::PhotoViewer] {
                                    assert_eq!(buttons.iter().filter(|s| std::mem::discriminant(&s.act) == std::mem::discriminant(&action)).count(), 1);
                                }
                                assert!(buttons.iter().any(|s| matches!(s.act, Act::Open(What::Convert))));
                                assert!(buttons.iter().any(|s| matches!(&s.act, Act::Url(url) if url == "ms-settings:defaultapps")));
                            }
                            What::Settings(Page::About) => assert!(buttons.iter().any(|s| matches!(s.act, Act::Open(What::ConfirmUninstall)))),
                            What::Settings(Page::Bar) => {
                                use smooth_core::config::{MaterialMode, MaterialTheme, WallpaperMode};
                                let mut cfg = st.cfg.clone();
                                for (name, m) in ["哑光黑曜石", "陶瓷白", "半透明烟熏"].into_iter().zip(MaterialTheme::ALL) {
                                    let Act::Set(set) = &buttons.iter().find(|s| s.label == name).unwrap().act else { panic!() };
                                    set(&mut cfg);
                                    assert_eq!(cfg.bar.material_mode, MaterialMode::Manual(*m));
                                }
                                for (name, mode) in ["跟随材质", "固定黑金", "固定白金", "固定暗影", "关闭"].into_iter().zip(WallpaperMode::ALL) {
                                    let Act::Set(set) = &buttons.iter().find(|s| s.label == name).unwrap().act else { panic!() };
                                    set(&mut cfg);
                                    assert_eq!(cfg.bar.wallpaper, *mode);
                                }
                                assert!(buttons.iter().any(|s| matches!(s.act, Act::Browse(crate::pick::Purpose::Wallpaper(_)))));
                                assert!(buttons.iter().any(|s| matches!(s.act, Act::DownloadWallpapers)));
                                let Act::Set(set) = &buttons.iter().find(|s| s.label == "播放动态壁纸").unwrap().act else { panic!() };
                                let video = cfg.bar.wallpaper_video;
                                set(&mut cfg);
                                assert_ne!(cfg.bar.wallpaper_video, video);
                                use smooth_core::config::{CursorMode, TrailStrength};
                                for (name, mode) in ["跟随材质", "固定黑金", "固定白金", "固定透明", "关闭"].into_iter().zip(CursorMode::ALL) {
                                    let Act::Set(set) = &buttons.iter().rev().find(|s| s.label == name).unwrap().act else { panic!() };
                                    set(&mut cfg);
                                    assert_eq!(cfg.bar.cursor, *mode);
                                }
                                for name in ["光标拖动流光特效", "白羊目光与下巴缓慢跟随鼠标（白金/半透版）", "克制"] {
                                    let Act::Set(set) = &buttons.iter().find(|s| s.label == name).unwrap().act else { panic!() };
                                    set(&mut cfg);
                                }
                                assert!(!cfg.bar.gaze && !cfg.bar.cursor_trail && cfg.bar.trail_strength == TrailStrength::Subtle);
                            }
                            What::Settings(Page::Look) => {
                                let mut cfg = st.cfg.clone();
                                for (i, preset) in smooth_core::config::GlassPreset::ALL.iter().enumerate() {
                                    let Act::Set(set) = &buttons[i].act else { panic!("missing glass preset") };
                                    set(&mut cfg);
                                    assert_eq!(cfg.look.preset, *preset);
                                }
                                for name in ["3D 果冻", "中间应用按分类竖杠分隔"] {
                                    let Act::Set(set) = &buttons.iter().find(|s| s.label == name).unwrap().act else { panic!() };
                                    set(&mut cfg);
                                }
                                assert!(cfg.bar.icon_style == smooth_core::config::IconStyle::Jelly3D && !cfg.bar.group_apps);
                            }
                            _ => {}
                        }
                    });
                }
            })?;
        }
        Ok(())
    }
}

fn cursor_gallery(gfx: &Gfx, path: &str) -> Result<()> {
    use crate::cursors::{raster, ROLES};
    use smooth_compose::painter::Align;
    use smooth_core::config::MaterialTheme::*;
    let (w, h) = (1416, 824);
    let bgra = gfx.offscreen(w, h, 1., |p| {
        let text = |label: &str, x: f32, y: f32, width: f32, size: f32, weight: u16, color: Color, align: Align| {
            p.text(label, rect(x, y, width, size * 1.65), Ui::style(size, weight, color, align));
        };
        p.fill(p.area(), 0., rgb(0x101319));
        text("CareyDesk", 32., 18., 184., 32., 650, rgb(0xf3f5f8), Align::Left);
        text("CNC  金属光标与拖动流光", 230., 23., 420., 25., 500, rgb(0xd2d9e1), Align::Left);
        text("4×  DETAIL      /      32   48   64   96  PX      /      V2.4.3", 788., 31., 594., 15., 600, rgb(0xadbaca), Align::Right);
        for (col, (m, title, sub, a, b, c, ink, accent)) in [
            (MatteObsidian, "黑金", "拉丝熔金   /   荧光冷白锋边", 0x292e38, 0x0c1016, 0x202129, 0xfaf8f4, 0xf1c780),
            (PorcelainWhite, "白金", "黑曜石钛   /   香槟金镶边", 0xfffefa, 0xe4e3de, 0xfffcf5, 0x202328, 0x845725),
            (TranslucentFrost, "半透", "烟熏铂银   /   香槟金锋边", 0x3b3936, 0x171615, 0x2c2a28, 0xf6f3ee, 0xdfb368),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 24. + col as f32 * 460.;
            let panel = rect(x, 92., 448., 708.);
            p.gradient_rect(panel, 23., &[(0., rgb(a)), (0.54, rgb(b)), (1., rgb(c))], (x, 100.), (x + 365., 798.));
            p.stroke(panel.inset(0.5, 0.5), 23., 1., Color::WHITE.alpha(0.19));
            let mid = x + 224.;
            text(title, x + 27., 110., 132., 30., 650, rgb(ink), Align::Left);
            text(sub, x + 124., 120., 296., 16., 550, rgb(accent), Align::Right);
            for radius in [143., 150.] {
                p.arc(mid, 322., radius, 1., 0.02, 0.98, rgb(ink).alpha(0.095));
            }
            for i in 0..60 {
                let (u, v) = (i as f32 * std::f32::consts::TAU / 60.).sin_cos();
                let r = if i % 5 == 0 { 135. } else { 140. };
                p.line((mid + u * r, 322. + v * r), (mid + u * 143., 322. + v * 143.), 1., rgb(ink).alpha(0.2));
            }
            let icon = |index: usize, size: usize, px: f32, py: f32| {
                let mut pixels = raster(m, ROLES[index], size, 0.08).rgba;
                for q in pixels.chunks_exact_mut(4) {
                    q.swap(0, 2);
                    for k in 0..3 {
                        q[k] = (q[k] as u16 * q[3] as u16 / 255) as u8;
                    }
                }
                let n = size as f32;
                p.image(&Bitmap::new(size as u32, size as u32, pixels), rect(px, py, n, n), 0., 1.);
            };
            icon(0, 256, mid - 104., 192.);
            for i in 0..10 {
                icon(i + 1, 46, x + 41. + (i % 5) as f32 * 80., 490. + (i / 5) as f32 * 60.);
            }
            p.line((x + 28., 618.), (x + 420., 618.), 1., rgb(ink).alpha(0.18));
            text("拖动与点击", x + 28., 635., 180., 15., 550, rgb(ink), Align::Left);
            let trail = Bitmap::new(432, 184, crate::cursor_trail::preview(m));
            p.image(&trail, rect(x + 8., 605., 432., 184.), 0., 1.);
            icon(0, 64, x + 365., 670.);
        }
    })?;
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

fn tactile_gallery(gfx: &Gfx, st: &mut State, name: &str, path: &str) -> Result<()> {
    use crate::tactile3d::{draw_recessed_well, draw_sculpture, draw_tactile_pill, palette, Sculpture::*};
    use smooth_compose::painter::Align;
    use smooth_core::config::{MaterialMode, MaterialTheme::*};
    let materials = name == "tactile-3materials";
    let scale = 3.;
    let mut ctx = Ctx { apps: 0, monitor: 1, w: 1800., h: 1080. };
    pick(st, "bar-playing");
    st.cfg.bar.icon_size = 32.;
    st.bin.count = 3;
    for (i, rank) in [5, 2, 2, 3, 4, 1, 0, 6].into_iter().enumerate() {
        let task = &mut st.tasks[i];
        task.pinned = i < 7;
        st.cfg.bar.drawer_groups.insert(task.id.clone(), smooth_core::config::Bar::DEFAULT_GROUPS[rank].1.into());
        let key = if task.id == "Notes" { crate::careydesk::ICON_CROWN } else { &task.id };
        let bitmap = crate::icons::load(key).map(|px| Bitmap::new(px.w, px.h, px.bgra));
        st.icons.borrow_mut().insert(task.id.clone(), bitmap);
    }
    let dock = layout::islands(st, &gfx.shared, &mut ctx)[0].1;
    let (width, height) = if materials { (dock.w + 80., 396.) } else { (838., 1156.) };
    let (w, h) = ((width * scale) as u32, (height * scale) as u32);
    let bgra = gfx.offscreen(w, h, scale, |p| {
        let label = |p: &Painter, text: &str, r: Rect, size: f32| p.text(text, r, Ui::style(size, 600, rgb(0x273248), Align::Left));
        if materials {
            let rows = [(MatteObsidian, "01    哑光黑曜石", 0xc6d0df, 0xe3e9f3), (PorcelainWhite, "02    陶瓷白", 0xd7ddea, 0xc1ccdc), (TranslucentFrost, "03    半透明烟熏", 0x3d3a36, 0x201e1c)];
            for (i, (m, title, from, to)) in rows.into_iter().enumerate() {
                let y = i as f32 * 132.;
                p.fill_gradient(rect(0., y, width, 132.), 0., &[(0., rgb(from)), (1., rgb(to))], true);
                label(p, title, rect(44., y + 12., 260., 25.), 14.);
                st.cfg.bar.material_mode = MaterialMode::Manual(m);
                if let Some(b) = &mut st.battery {
                    b.percent = [76, 48, 9][i];
                    b.charging = i == 1;
                    b.plugged = b.charging;
                }
                let r = rect(40., y + 47., dock.w, dock.h);
                draw_glass(p, palette(m), r, views::radius(&What::Island(Island::Apps), r.h));
                view(p, st, ctx, &What::Island(Island::Apps), r);
            }
        } else {
            p.fill_gradient(p.area(), 0., &[(0., rgb(0xe9eef7)), (1., rgb(0xc1cbdf))], false);
            let rows = [
                ("01   环轨珍珠", OrbitRingPearl),
                ("02   立方阵", CubeMatrix3x3),
                ("03   玻璃叠盘", StackedGlassDiscs),
                ("04   金环八面体", FacetedOctahedronGold),
                ("05   液态水银", LiquidMercuryBlobs),
                ("06   牛顿摆", NewtonsCradle),
                ("07   双纽线", InfinityTrackBeads),
                ("08   三叶结", LavenderTrefoilKnot),
            ];
            label(p, "动效相位", rect(24., 12., 112., 36.), 15.);
            for (col, phase) in [0., 0.18, 0.41, 0.72].into_iter().enumerate() {
                let x = 145. + col as f32 * 171.;
                label(p, &format!("{:02} %", (phase * 100.) as u32), rect(x + 57., 12., 94., 36.), 13.);
                for (row, (title, kind)) in rows.iter().enumerate() {
                    let y = 60. + row as f32 * 136.;
                    if col == 0 {
                        label(p, title, rect(24., y, 118., 120.), 13.);
                    }
                    let m = if (row + col) % 2 == 0 { MatteObsidian } else { PorcelainWhite };
                    let a = rect(x, y, 156., 120.);
                    draw_tactile_pill(p, a, m);
                    draw_recessed_well(p, a.center(111., 111.), m);
                    draw_sculpture(p, a.center(105., 105.), *kind, phase, true);
                }
            }
        }
    })?;
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

fn drawer_icons(st: &mut State) {
    // Use installed icon resources for the fixture, without exposing the live app list.
    let apps = os::apps::installed();
    let tools = crate::install::home().join("tools");
    for app in &st.apps {
        let tool = tools.join(format!("{}.exe", app.name));
        let key = match app.name.as_str() {
            "CareyDock" => Some(crate::careydesk::ICON_CROWN.to_string()),
            "CareyClash" => Some(crate::careydesk::ICON_CLASH.to_string()),
            _ if tool.is_file() => Some(tool.display().to_string()),
            _ => apps.iter().find(|a| a.name.eq_ignore_ascii_case(&app.name) || a.name.starts_with(&format!("{} ", app.name))).map(|a| a.id.clone()),
        };
        if let Some(key) = key {
            st.cfg.bar.icons.insert(app.id.clone(), key);
        }
    }
}

fn material_audit(gfx: &Rc<Gfx>, st: &mut State, path: &str) -> Result<()> {
    use smooth_core::config::{MaterialMode, MaterialTheme::*};
    let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
    let (w, h) = (3300, 1180);
    let bgra = gfx.offscreen(w, h, 2., |p| {
        p.fill_gradient(p.area(), 0., &[(0., rgb(0xa5b6cd)), (1., rgb(0x7086a2))], true);
        for (i, m) in [MatteObsidian, PorcelainWhite, TranslucentFrost].into_iter().enumerate() {
            let x = 15. + 545. * i as f32;
            st.cfg.bar.material_mode = MaterialMode::Manual(m);
            st.pal = crate::tactile3d::palette(m);
            let page = What::Settings(Page::Bar);
            let frame = rect(x, 15., 530., 316.);
            p.clip(frame);
            view(p, st, ctx, &page, rect(x - 216., 15., 746., 620.));
            p.unclip();
            let dialog = What::Menu(Menu::InstallCatalogApp(2));
            view(p, st, ctx, &dialog, rect(x + 58., 351., 414., 172.));
            let tip = What::Tip("Wallpaper Engine".into());
            let (tw, th) = views::size(st, &gfx.shared, ctx, &tip);
            view(p, st, ctx, &tip, rect(x + 265. - tw / 2., 540., tw, th));
        }
    })?;
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

fn panel_gallery(gfx: &Rc<Gfx>, st: &mut State, path: &str) -> Result<()> {
    use smooth_core::config::{MaterialMode, MaterialTheme::*};
    pick(st, "home");
    pick(st, "drawer");
    drawer_icons(st);
    st.cfg.bar.drawer_columns = 8;
    let ctx = Ctx { apps: 0, monitor: 1, w: 2400., h: 1440. };
    let height = views::size(st, &gfx.shared, ctx, &What::Home).1;
    let (w, h) = (2292, ((height + 56.) * 2.) as u32);
    let mut bgra = vec![];
    for _ in 0..2 {
        bgra = gfx.offscreen(w, h, 1., |p| {
            for (row, m) in [MatteObsidian, PorcelainWhite].into_iter().enumerate() {
                let y = row as f32 * (height + 56.);
                st.cfg.bar.material_mode = MaterialMode::Manual(m);
                let (a, b) = if row == 0 { (0x637289, 0x29374e) } else { (0xb4c3d9, 0xe3eaf3) };
                p.fill_gradient(rect(0., y, w as f32, height + 56.), 0., &[(0., rgb(a)), (1., rgb(b))], true);
                for (page, r) in
                    [(What::Home, rect(28., y + 28., 488., height)), (What::Drawer, rect(540., y + 28., 820., height)), (What::Settings(Page::Bar), rect(1384., y + 43., 880., height - 30.))]
                {
                    view(p, st, ctx, &page, r);
                }
            }
        })?;
        let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
        for k in wanted {
            let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            st.icons.borrow_mut().insert(k, i);
        }
    }
    os::image::save_png(std::path::Path::new(path), &Pixels { w, h, bgra })
}

/// Exercise real DIP layout, status controls and the same wing texture used by the video compositor.
fn multi_monitor(gfx: &Rc<Gfx>, st: &mut State, dir: &std::path::Path, assets: &std::path::Path) -> Result<()> {
    use crate::backdrop::{content_size, extension};
    use smooth_compose::painter::Align;
    use smooth_core::config::{MaterialMode, MaterialTheme::*, WallpaperFit};
    st.cfg.bar.material_mode = MaterialMode::Manual(PorcelainWhite);
    st.cfg.bar.icon_style = smooth_core::config::IconStyle::Tactile3D;
    st.cfg.bar.all_screens = true;
    st.cfg.bar.secondary_full = false;
    st.pal = crate::tactile3d::palette(PorcelainWhite);
    st.main = 1;
    st.cfg.general.name = "".into();
    st.code = None;
    st.track = None;
    let load = |name: &str| -> Result<_> {
        let img = os::image::load(&assets.join(name).to_string_lossy(), 8192)?;
        Ok(Bitmap::new(img.w, img.h, img.bgra))
    };
    let white = load("whitegold.jpg")?;
    let movie = load("shadow.jpg")?;
    let mut screens = Vec::new();
    let mut details = Vec::new();
    for (name, w, h, scale, monitor, full) in
        [("wide", 5120, 1440, 1.75, 1, false), ("secondary", 3440, 1440, 2., 2, false), ("cinema", 3440, 1440, 2., 2, true), ("portrait", 1080, 1920, 2., 1, false)]
    {
        let mut ctx = Ctx { monitor, w: w as f32 / scale, h: h as f32 / scale, apps: 0 };
        for win in &mut st.wins {
            win.monitor = monitor;
        }
        st.monitor = monitor;
        let hide = full && st.cfg.bar.hidden_by_fullscreen(name, monitor == 1);
        let mut carrier = None;
        let bgra = gfx.offscreen(w, h, scale, |p| {
            let area = p.area();
            if full {
                p.image(&movie, area, 0., 1.);
            } else if let Some((cw, ch)) = content_size(ctx.w, ctx.h, 16. / 9., WallpaperFit::SmartUltrawide) {
                p.image(&white, area.center(cw, ch), 0., 1.);
                p.image(&extension(PorcelainWhite, cw / ctx.w, ctx.w / ctx.h), area, 0., 1.);
            } else {
                p.image(&white, area, 0., 1.);
            }
            if name == "wide" {
                for (x, f, label) in [(0., 0.25, "25%"), (0.25, 0.5, "50%"), (0.75, 0.25, "25%")] {
                    let r = rect(ctx.w * x + 7., 9., ctx.w * f - 14., ctx.h - layout::STRIP - 18.);
                    p.stroke(r, 19., 2., rgb(0x967043).alpha(0.55));
                    p.text(label, rect(r.x + 22., 20., 124., 50.), Ui::style(27., 600, rgb(0x8b693c), Align::Left));
                }
            }
            if !hide {
                let (i, r) = layout::islands(st, &gfx.shared, &mut ctx)[0];
                let what = What::Island(i);
                draw_glass(p, st.pal, r, views::radius(&what, r.h));
                let out = view(p, st, ctx, &what, r);
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::ReturnDesktop)));
                assert!(out.spots.iter().all(|s| s.r.right() <= r.w + 0.5));
                if monitor == 2 {
                    assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Drawer)));
                }
                carrier = Some(r);
            }
        })?;
        if let Some(r) = carrier {
            let x = (r.x * scale).floor() as usize;
            let y = (r.y * scale).floor() as usize;
            let width = (r.w * scale).ceil() as usize;
            let height = (r.h * scale).ceil() as usize;
            let mut crop = Vec::new();
            for j in y..y + height {
                let start = (j * w as usize + x) * 4;
                crop.extend_from_slice(&bgra[start..start + width * 4]);
            }
            details.push(Bitmap::new(width as u32, height as u32, crop));
        }
        let px = Pixels { w, h, bgra };
        os::image::save_png(&dir.join(format!("{name}.png")), &px)?;
        screens.push(Bitmap::new(w, h, px.bgra));
    }
    let (w, h) = (1600, 1000);
    let bgra = gfx.offscreen(w, h, 1., |p| {
        let label = |text: &str, x: f32, y: f32, width: f32, size: f32, color: u32| {
            p.text(text, rect(x, y, width, size * 1.5), Ui::style(size, 600, rgb(color), Align::Left));
        };
        p.fill(p.area(), 0., rgb(0x111922));
        label("CareyDesk   /   2.43", 36., 17., 520., 32., 0xf2f5f7);
        label("多屏适配    ·    原生离屏渲染", 1173., 22., 410., 23., 0xcacfd5);
        label("01     49 英寸    32:9     /     5120 × 1440       白金白羊智能延展     ·     三栏办公", 38., 78., 1100., 20., 0xe6c799);
        label("03     9:16    /    1080 × 1920", 1173., 78., 398., 20., 0xe6c799);
        p.image(&screens[0], rect(36., 119., 1104., 310.5), 10., 1.);
        p.image(&screens[3], rect(1173., 119., 390., 693.33), 10., 1.);
        label("底栏细节", 38., 454., 130., 17., 0xb9c4ce);
        p.image_fit(&details[0], rect(154., 446., 986., 51.), 1.);
        label("02     34 英寸    21:9     /     3440 × 1440", 36., 526., 530., 20., 0xe6c799);
        label("全屏播放     /     底栏隐藏，壁纸暂停", 604., 526., 550., 20., 0xe6c799);
        p.image(&screens[1], rect(36., 570., 538., 225.21), 10., 1.);
        p.image(&screens[2], rect(602., 570., 538., 225.21), 10., 1.);
        label("副屏极简栏     /     本屏窗口、日期时间与回桌面", 36., 823., 600., 18., 0xc9d1da);
        p.image_fit(&details[1], rect(36., 868., 515., 84.), 1.);
        label("全屏退出后恢复本屏工作区", 602., 823., 540., 18., 0xc9d1da);
        label("Hover Peek", 602., 873., 310., 26., 0xf2f5f7);
        label("悬停 350 ms 预览当前屏桌面", 602., 921., 550., 18., 0xc9d1da);
        label("竖屏紧凑栏     /     200% 缩放", 1173., 834., 399., 18., 0xc9d1da);
        p.image_fit(&details[2], rect(1173., 879., 390., 64.), 1.);
    })?;
    os::image::save_png(&dir.join("overview.png"), &Pixels { w, h, bgra })
}
