//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

pub const DOCUMENT: &str = "文档内容";

pub fn document_query(q: &str) -> Option<&str> {
    let q = q.trim();
    if let Some(term) = q.strip_prefix("doc:") {
        return (!term.trim().is_empty()).then_some(term.trim());
    }
    (q.chars().count() >= 2).then_some(q)
}

fn rank(q: &str, name: &str, pinyin: bool) -> Option<i32> {
    let literal = search::score(q, name);
    if !pinyin || name.is_ascii() {
        return literal;
    }
    literal.max(smooth_core::pinyin::match_query(name, q).map(|m| m.score))
}

pub fn merge_files(st: &mut State, query: &str, files: Vec<smooth_platform::files::Hit>, docs: Vec<smooth_core::doc_search::DocumentHit>) {
    if query != st.draft(Field::Search).trim() {
        return;
    }
    let selected = st.results.get(st.selected).filter(|_| st.selected != 0).map(|h| (h.title.clone(), h.icon.clone()));
    let same_path = |a: &IconRef, b: &IconRef| matches!((a,b),(IconRef::File(x),IconRef::File(y)) if x.eq_ignore_ascii_case(y));
    for f in files {
        let mut h = file_hit(&f);
        h.score = rank(query, &f.name, st.cfg.search.pinyin_search_enabled).unwrap_or(160).clamp(120, 900) - 60;
        if !st.results.iter().any(|r| same_path(&r.icon, &h.icon)) {
            st.results.push(h);
        }
    }
    for d in docs {
        let path = d.path.to_string_lossy().into_owned();
        let name = d.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut h = file_hit(&smooth_platform::files::Hit { name, path, folder: false });
        h.kind = DOCUMENT;
        h.sub = d.snippet;
        h.score = 220;
        st.results.retain(|r| !same_path(&r.icon, &h.icon));
        st.results.push(h);
    }
    sort(&mut st.results);
    st.selected = selected.and_then(|(title, icon)| st.results.iter().position(|h| h.icon == icon && h.title == title)).unwrap_or(0);
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() || q.starts_with("doc:") {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && ["timer", "minutnik"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
        }
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    let score = |name: &str| rank(q, name, st.cfg.search.pinyin_search_enabled);
    for a in &st.apps {
        let alias = if a.name.eq_ignore_ascii_case("wechat") || a.name.eq_ignore_ascii_case("weixin") { score("微信") } else { None };
        if let Some(s) = score(&a.name).max(alias) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 12] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() {
            continue;
        }
        if let Some(s) = score(tr(name)).max(score(name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = score(tr(name)).max(score(name)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
        }
    }
    let manager = if st.cfg.tools.enable_task_manager { Act::TaskManager } else { Act::Url("taskmgr.exe".into()) };
    for (name, alias, glyph, act) in [
        ("文件管理器", "CareyFiles", g::FOLDER, Act::Files),
        ("任务管理器", "Task Manager CareyTaskMgr", g::SPEED, manager),
        ("磁盘分析", "CareyDisk", g::DISK, Act::DiskAnalyzer),
        ("磁盘维护", "CareyClean 磁盘清理 重复文件 软件卸载 启动项", g::DISK, Act::DiskCleaner),
        ("秒开看图器", "CareyPhoto", g::PICTURE, Act::PhotoViewer),
        ("计算器", "Calculator", g::CALC, Act::Url("calc.exe".into())),
        ("图片格式转换", "convert", g::PICTURE, Act::Open(What::Convert)),
    ] {
        if matches!(act, Act::Open(What::Convert)) && !st.cfg.converter.ring_enabled
            || matches!(act, Act::DiskAnalyzer | Act::DiskCleaner) && !st.cfg.tools.enable_disk_tools
            || matches!(act, Act::PhotoViewer) && !st.photo_available
        {
            continue;
        }
        if let Some(s) = score(name).max(score(alias)) {
            if !v.iter().any(|h| h.title == name || h.title.eq_ignore_ascii_case(alias)) {
                v.push(hit(name, smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 20));
            }
        }
    }
    for page in Page::ALL {
        let (glyph, name) = crate::views::settings::page(page);
        if let Some(s) = score(name) {
            if !v.iter().any(|h| h.title == name) {
                v.push(hit(name, smooth_core::APP, IconRef::Glyph(glyph), tr("Settings"), Act::Open(What::Settings(page)), s - 35));
            }
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = score(&w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &format!("{} {}", tr("Search with"), e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    // Reserve up to two rows on the first page for the document group.
    let Some(first) = v.iter().position(|h| h.kind == DOCUMENT) else { return };
    let count = v[first..].iter().take_while(|h| h.kind == DOCUMENT).count();
    let at = crate::views::start::ROWS - count.min(2);
    if first > at {
        v[at..first + count].rotate_right(count);
    }
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !query.trim().is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn pinyin_and_document_groups_share_one_ranking() {
        let mut st = state();
        st.apps.push(smooth_platform::apps::App { id: "wechat".into(), name: "微信".into(), ..Default::default() });
        for (q, expected) in [("wx", "微信"), ("weixin", "微信"), ("jsq", "计算器"), ("wj", "文件管理器"), ("rw", "任务管理器")] {
            assert_eq!(results(&st, q)[0].title, expected);
        }
        st.cfg.search.pinyin_search_enabled = false;
        assert!(!results(&st, "wx").iter().any(|h| h.title == "微信"));
        assert_eq!(document_query("doc: 文"), Some("文"));
        assert_eq!(document_query("文"), None);
        assert!(results(&st, "doc:文").is_empty());
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("note"));
        st.results = results(&st, "note");
        let doc = smooth_core::doc_search::DocumentHit { path: "notes.pdf".into(), snippet: "note text".into() };
        merge_files(&mut st, "note", vec![], vec![doc]);
        merge_files(&mut st, "note", vec![smooth_platform::files::Hit { name: "notes.pdf".into(), path: "notes.pdf".into(), folder: false }], vec![]);
        assert_eq!(st.results[0].title, "Notepad");
        assert_eq!(st.results.iter().filter(|h| h.title == "notes.pdf").count(), 1);
        assert_eq!(st.results.iter().find(|h| h.kind == DOCUMENT).unwrap().sub, "note text");
        let top = st.results[0].clone();
        st.results.extend(vec![top; 10]);
        sort(&mut st.results);
        assert!(st.results.iter().take(crate::views::start::ROWS).any(|h| h.kind == DOCUMENT));
    }
    #[test]
    fn maintenance_has_one_result_and_honors_the_disk_switch() {
        let mut st = state();
        for q in ["CareyClean", "磁盘清理", "启动项"] {
            assert_eq!(results(&st, q).iter().filter(|h| matches!(h.act, Act::DiskCleaner)).count(), 1);
        }
        st.photo_available = true;
        assert_eq!(results(&st, "CareyPhoto").iter().filter(|h| matches!(h.act, Act::PhotoViewer)).count(), 1);
        st.cfg.tools.enable_disk_tools = false;
        assert!(!results(&st, "磁盘").iter().any(|h| matches!(h.act, Act::DiskCleaner | Act::DiskAnalyzer)));
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), format!("{} 10m", tr("Timer")));
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), tr("Shut down"));
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = (tr("Open file location"), tr("Uninstall…"));
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, tr("App settings")].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    // Match the translation function, not the suffix of push_str or other identifiers.
                    for (at, prefix) in s.match_indices("tr(\"") {
                        if s[..at].ends_with(|c: char| c == '_' || c.is_alphanumeric()) {
                            continue;
                        }
                        if let Some((key, _)) = s[at + prefix.len()..].split_once("\")") {
                            out.push(key.to_owned());
                        }
                    }
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
