//! CareyDesk v1.01 native extensions on top of Smooth:
//! - Startup & background ingestion of CareyDock Workbench + MediaDock live data (127.0.0.1:4399)
//! - Native "问候语" CareyDock Work Hub (CareyDock top entry + today's tasks with 1-click T3 dispatch + MediaDock modules & latest 5 articles)
//! - User-editable icon categories (managed safely in Settings -> 分类与图标; locked on bar against mis-touch)
//! - CareyClash dock-anchor handoff (`clash-anchor.json`) so CareyClash v1.03 Transparent Glass theme embeds above its icon
//! - Zero-lag memoized categorized icon islands + bulletproof T3 icon discovery + 1-click Return-to-Desktop + Recent folders

use crate::jobs::{Link, Msg};
use crate::state::State;
use serde::{Deserialize, Serialize};
use smooth_compose::Bitmap;
use smooth_core::config::Island;
use smooth_platform::apps::App as InstalledApp;
use smooth_platform::image::Pixels;
use smooth_platform::tray;
use smooth_platform::util;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub const ICON_CROWN: &str = "carey:crown";
pub const ICON_WORKBENCH: &str = "carey:w";
pub const ICON_MEDIADOCK: &str = "carey:m";
pub const ICON_CLASH: &str = "carey:clash";
pub const ICON_USAGE: &str = "carey:usage";

const PNG_CROWN: &[u8] = include_bytes!("../res/careydock_crown.png");
const PNG_W: &[u8] = include_bytes!("../res/workbench_w.png");
const PNG_M: &[u8] = include_bytes!("../res/mediadock_m.png");
const PNG_CLASH: &[u8] = include_bytes!("../res/careyclash_logo.png");
const PNG_USAGE: &[u8] = include_bytes!("../res/usage_bolt.png");

pub fn load_brand_icon(key: &str, px: i32) -> Option<Pixels> {
    let bytes = match key {
        ICON_CROWN => PNG_CROWN,
        ICON_WORKBENCH => PNG_W,
        ICON_MEDIADOCK => PNG_M,
        ICON_CLASH => PNG_CLASH,
        ICON_USAGE => PNG_USAGE,
        _ => return None,
    };
    smooth_platform::image::decode(bytes, px.max(64) as u32).ok()
}

pub fn preload_brand_icons(st: &State) {
    let mut cache = st.icons.borrow_mut();
    for key in [ICON_CROWN, ICON_WORKBENCH, ICON_MEDIADOCK, ICON_CLASH, ICON_USAGE] {
        if let Some(px) = load_brand_icon(key, 96) {
            cache.insert(key.into(), Some(Bitmap::new(px.w, px.h, px.bgra)));
        }
    }
}

// =========================================================================
// Live CareyDock Workbench + MediaDock Ingestion (127.0.0.1:4399)
// =========================================================================
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkbenchTaskItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub machine: String,
    pub dispatched_thread_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaArticleItem {
    pub id: u64,
    pub title: String,
    pub platform: String,
    pub created: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HubSnapshot {
    pub online: bool,
    pub date: String,
    pub tasks: Vec<WorkbenchTaskItem>,
    pub articles: Vec<MediaArticleItem>,
}

pub const MEDIA_MODULES: &[(&str, &str)] = &[
    ("📡 资讯雷达", "http://127.0.0.1:4399/media#tab=0"),
    ("✨ 内容工坊", "http://127.0.0.1:4399/media#tab=1"),
    ("🚀 发布排期", "http://127.0.0.1:4399/media#tab=2"),
    ("📊 数据复盘", "http://127.0.0.1:4399/media#tab=3"),
    ("📱 排版演示", "http://127.0.0.1:4399/media#tab=4"),
];

fn decode_chunked(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let Some(crlf) = raw[i..].windows(2).position(|w| w == b"\r\n") else { break };
        let hex = std::str::from_utf8(&raw[i..i + crlf]).unwrap_or("").split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else { break };
        i += crlf + 2;
        if len == 0 || i + len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[i..i + len]);
        i += len + 2;
    }
    out
}

fn local_http_request(method: &str, path: &str, extra_headers: &[(&str, &str)], body: Option<&str>) -> Option<String> {
    let mut stream = TcpStream::connect_timeout(&"127.0.0.1:4399".parse().ok()?, Duration::from_millis(1200)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:4399\r\nConnection: close\r\n");
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes()).ok()?;
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).ok()?;
    }
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    let sep = resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&resp[..sep]).to_lowercase();
    let payload = &resp[sep + 4..];
    let decoded = if head.contains("transfer-encoding: chunked") {
        decode_chunked(payload)
    } else {
        payload.to_vec()
    };
    String::from_utf8(decoded).ok()
}

fn status_label(s: &str) -> String {
    match s {
        "pending" => "待安排".into(),
        "in_progress" | "running" | "dispatched" => "进行中".into(),
        "done" | "completed" => "已完成".into(),
        "delayed" => "延后".into(),
        "overnight_queued" => "夜班队列".into(),
        "blocked" => "卡点待确认".into(),
        other if !other.is_empty() => other.into(),
        _ => "待安排".into(),
    }
}

fn platform_label(p: &str) -> String {
    match p {
        "wechat" => "公众号".into(),
        "xiaohongshu" => "小红书".into(),
        "douyin_shipinhao" => "抖音·视频号".into(),
        "bilibili" => "B站".into(),
        "x_youtube" => "X·YouTube".into(),
        other if !other.is_empty() => other.into(),
        _ => "多端".into(),
    }
}

/// Fetches live today's Workbench tasks + latest 5 MediaDock articles from local CareyDock Hub (127.0.0.1:4399).
pub fn fetch_hub_snapshot() -> HubSnapshot {
    let mut snap = HubSnapshot::default();

    // 1. Workbench tasks
    if let Some(txt) = local_http_request("GET", "/api/workbench", &[], None) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            snap.online = true;
            snap.date = v
                .get("date")
                .or_else(|| v.get("today"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(items) = v.pointer("/plan/items").and_then(|x| x.as_array()) {
                for it in items {
                    let id = it.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let title = it.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    if title.is_empty() {
                        continue;
                    }
                    let status = status_label(it.get("status").and_then(|x| x.as_str()).unwrap_or(""));
                    let machine = it.get("machineId").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let dispatched_thread_id = it
                        .get("dispatchedThreadId")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    snap.tasks.push(WorkbenchTaskItem { id, title, status, machine, dispatched_thread_id });
                }
            }
        }
    }

    // 2. MediaDock latest 5 articles (live space)
    if let Some(txt) = local_http_request("GET", "/media/api/state", &[("x-space", "live")], None) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            snap.online = true;
            if let Some(topics) = v.get("topics").and_then(|x| x.as_array()) {
                let mut list: Vec<MediaArticleItem> = topics
                    .iter()
                    .filter_map(|t| {
                        let id = t.get("id").and_then(|x| x.as_u64())?;
                        let title = t.get("title").and_then(|x| x.as_str())?.trim().to_string();
                        if title.is_empty() {
                            return None;
                        }
                        let platform = platform_label(t.get("platform").and_then(|x| x.as_str()).unwrap_or(""));
                        let created = t.get("created").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        Some(MediaArticleItem { id, title, platform, created })
                    })
                    .collect();
                list.sort_by(|a, b| b.id.cmp(&a.id));
                list.truncate(5);
                snap.articles = list;
            }
        }
    }

    snap
}

/// Starts automatic startup & periodic ingestion from local T3/CareyDock (127.0.0.1:4399).
pub fn start_hub_sync(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-hub-sync", move || {
        let mut last = HubSnapshot::default();
        loop {
            let now = fetch_hub_snapshot();
            if now != last {
                last = now.clone();
                link.send(Msg::HubData(now.clone()));
            }
            // Retry fast (5s) at boot until CareyDock comes online; once online, refresh every 20s
            std::thread::sleep(Duration::from_secs(if now.online { 20 } else { 5 }));
        }
    });
}

pub fn spawn_hub_refresh(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-hub-refresh", move || {
        link.send(Msg::HubData(fetch_hub_snapshot()));
    });
}

/// Bring running T3 Code window to foreground, or launch T3 Code cleanly if not running.
pub fn focus_or_launch_t3(t3_id: Option<String>) {
    // Try activating an existing T3 window first
    unsafe {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        struct Ctx {
            found: HWND,
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            if !IsWindowVisible(h).as_bool() {
                return BOOL(1);
            }
            let ctx = &mut *(l.0 as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if let Some(p) = util::process_path(pid) {
                let low = p.to_lowercase();
                if low.ends_with("t3 code (beta).exe") || low.ends_with("t3 code.exe") || low.ends_with("\\t3.exe") {
                    ctx.found = h;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let mut ctx = Ctx { found: HWND::default() };
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
        if !ctx.found.0.is_null() {
            smooth_platform::wins::activate(ctx.found.0 as isize);
            return;
        }
    }
    if let Some(id) = t3_id.or_else(discover_t3_on_disk) {
        smooth_platform::apps::launch(&id, false);
    }
}

/// 1-click Workbench Dispatch ("一键安排"):
/// 1) Calls `/api/workbench/tasks/prepare-dispatch` to create desktop folder & build the execution prompt
/// 2) Calls `/api/workbench/tasks/dispatch` (`launchThread: true`) to open/pre-fill the T3 conversation
/// 3) Activates T3 Code and jumps straight to the dispatched thread link!
pub fn dispatch_workbench_task(date: String, task_id: String, existing_thread: String, t3_id: Option<String>, link: Link) {
    util::thread("careydesk-dispatch", move || {
        // If already dispatched to a T3 thread, jump straight to that thread in T3!
        if !existing_thread.is_empty() {
            focus_or_launch_t3(t3_id);
            if let Some(deep) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &existing_thread)) {
                util::open(&deep);
            }
            link.send(Msg::HubStatus("已直达该任务的 T3 对话".into()));
            return;
        }

        link.send(Msg::HubStatus("正在一键准备文件夹与提示词并打开 T3…".into()));
        let prep_body = serde_json::json!({ "date": date, "taskId": task_id }).to_string();
        let Some(prep_txt) = local_http_request("POST", "/api/workbench/tasks/prepare-dispatch", &[], Some(&prep_body)) else {
            focus_or_launch_t3(t3_id);
            spawn_workbench_fallback("http://127.0.0.1:4399/workbench.html");
            link.send(Msg::HubStatus("未连接到 CareyDock (4399)，已打开 T3 与工作台".into()));
            return;
        };
        let Ok(prep_v) = serde_json::from_str::<serde_json::Value>(&prep_txt) else {
            link.send(Msg::HubStatus("准备提示词返回解析失败".into()));
            return;
        };
        let prompt = prep_v.get("prompt").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let already_tid = prep_v.pointer("/task/dispatchedThreadId").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if !already_tid.is_empty() {
            focus_or_launch_t3(t3_id);
            if let Some(deep) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &already_tid)) {
                util::open(&deep);
            }
            link.send(Msg::HubStatus("该任务已有对话，已直接跳转 T3".into()));
            link.send(Msg::HubData(fetch_hub_snapshot()));
            return;
        }
        if prompt.is_empty() {
            focus_or_launch_t3(t3_id);
            spawn_workbench_fallback("http://127.0.0.1:4399/workbench.html");
            link.send(Msg::HubStatus("已打开工作台，请在弹窗确认提示词".into()));
            return;
        }

        let disp_body = serde_json::json!({
            "date": date,
            "taskId": task_id,
            "prompt": prompt,
            "launchThread": true
        })
        .to_string();
        let disp_res = local_http_request("POST", "/api/workbench/tasks/dispatch", &[], Some(&disp_body));
        let new_tid = disp_res
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| {
                v.get("dispatchedThreadId")
                    .or_else(|| v.get("threadId"))
                    .or_else(|| v.pointer("/task/dispatchedThreadId"))
                    .and_then(|x| x.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();

        focus_or_launch_t3(t3_id);
        if !new_tid.is_empty() {
            std::thread::sleep(Duration::from_millis(250));
            if let Some(deep) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &new_tid)) {
                util::open(&deep);
            }
        }
        link.send(Msg::HubStatus("🚀 已一键安排并跳转至 T3 对话！".into()));
        link.send(Msg::HubData(fetch_hub_snapshot()));
    });
}

/// Open T3 Code AND jump directly into CareyDock / MediaDock (dedicated Firefox window or app window).
pub fn open_in_t3_and_web(t3_id: Option<String>, url: String, prefer_firefox: bool) {
    util::thread("careydesk-open-t3-web", move || {
        focus_or_launch_t3(t3_id);
        std::thread::sleep(Duration::from_millis(160));
        if prefer_firefox {
            if let Some(ff) = find_firefox_exe() {
                let _ = Command::new(ff).arg("-new-window").arg(&url).creation_flags(CREATE_NO_WINDOW.0).spawn();
                return;
            }
        }
        spawn_workbench_fallback(&url);
    });
}

fn spawn_workbench_fallback(url: &str) {
    if let Some(exe) = find_chromium_app_browser() {
        let _ = Command::new(exe).arg(format!("--app={url}")).creation_flags(CREATE_NO_WINDOW.0).spawn();
    } else {
        util::open(url);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiFolder {
    pub path: String,
    pub name: String,
    pub drive: String,
    pub source: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FolderStore {
    #[serde(default)]
    folders: Vec<RegisteredFolder>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RegisteredFolder {
    path: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockToolKind {
    CareyDock,
    Workbench,
    MediaDock,
}

impl DockToolKind {
    pub fn from_url(url: &str) -> Self {
        let low = url.to_lowercase();
        if low.contains("workbench") {
            Self::Workbench
        } else if low.contains("/media") {
            Self::MediaDock
        } else {
            Self::CareyDock
        }
    }
    pub fn url(self) -> &'static str {
        match self {
            Self::CareyDock => "http://127.0.0.1:4399/",
            Self::Workbench => "http://127.0.0.1:4399/workbench.html",
            Self::MediaDock => "http://127.0.0.1:4399/media",
        }
    }
    fn natural_width(self) -> i32 {
        match self {
            Self::CareyDock => 580,
            Self::Workbench => 780,
            Self::MediaDock => 780,
        }
    }
    fn prefers_firefox(self) -> bool {
        matches!(self, Self::Workbench | Self::MediaDock)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AnchorPx {
    pub icon_cx: i32,
    pub bar_top: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
}

#[derive(Clone, Copy, Debug)]
struct TrackedWin {
    hwnd: isize,
}

fn find_firefox_exe() -> Option<String> {
    let mut candidates = vec![
        r"C:\Program Files\Mozilla Firefox\firefox.exe".to_string(),
        r"C:\Program Files (x86)\Mozilla Firefox\firefox.exe".to_string(),
    ];
    if let Some(la) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(la).join(r"Mozilla Firefox\firefox.exe").to_string_lossy().into_owned());
    }
    candidates.into_iter().find(|p| Path::new(p).is_file())
}

fn find_chromium_app_browser() -> Option<&'static str> {
    [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
}

fn spawn_dock_web(kind: DockToolKind, w: i32, h: i32) {
    let url = kind.url();
    if kind.prefers_firefox() {
        if let Some(ff) = find_firefox_exe() {
            let _ = Command::new(ff).arg("-new-window").arg(url).creation_flags(CREATE_NO_WINDOW.0).spawn();
            return;
        }
    }
    if let Some(exe) = find_chromium_app_browser() {
        let _ = Command::new(exe)
            .arg(format!("--app={url}"))
            .arg(format!("--window-size={w},{h}"))
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
    } else {
        util::open(url);
    }
}

fn tracked_windows() -> &'static Mutex<HashMap<DockToolKind, TrackedWin>> {
    static MAP: OnceLock<Mutex<HashMap<DockToolKind, TrackedWin>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Write CareyClash's exact dock-icon anchor coordinates to `%APPDATA%\CareyDesk\clash-anchor.json`
/// so CareyClash v1.03 natively embeds itself centered directly above its CareyDesk icon!
fn write_clash_anchor(anchor: AnchorPx) {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(util::data_dir);
    let dir = roaming.join("CareyDesk");
    let _ = std::fs::create_dir_all(&dir);
    let ts = util::now();
    let json = serde_json::json!({
        "iconCx": anchor.icon_cx,
        "barTop": anchor.bar_top,
        "screenLeft": anchor.work_left,
        "screenTop": anchor.work_top,
        "screenWidth": anchor.work_right - anchor.work_left,
        "screenHeight": anchor.work_bottom - anchor.work_top,
        "workLeft": anchor.work_left,
        "workTop": anchor.work_top,
        "workRight": anchor.work_right,
        "updatedAt": ts
    });
    let _ = std::fs::write(dir.join("clash-anchor.json"), json.to_string());
}

fn match_dock_tool_title(title: &str, exe: &str) -> Option<DockToolKind> {
    let low_exe = exe.to_lowercase();
    let is_browser = low_exe.ends_with("firefox.exe") || low_exe.ends_with("msedge.exe") || low_exe.ends_with("chrome.exe");
    if !is_browser {
        return None;
    }
    let low = title.to_lowercase();
    if low.contains("分工") || low.contains("节奏工作台") || low.contains("workbench") || low.contains("127.0.0.1:4399/workbench") {
        Some(DockToolKind::Workbench)
    } else if low.contains("mediadock") || low.contains("媒体工作台") || low.contains("新媒体") || low.contains("127.0.0.1:4399/media") {
        Some(DockToolKind::MediaDock)
    } else if low.contains("careydock") || low.contains("127.0.0.1:4399") {
        Some(DockToolKind::CareyDock)
    } else {
        None
    }
}

fn find_all_dock_tool_windows() -> Vec<(DockToolKind, windows::Win32::Foundation::HWND, windows::Win32::Foundation::RECT, bool)> {
    unsafe {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;
        struct Ctx {
            out: Vec<(DockToolKind, HWND, RECT, bool)>,
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            let ctx = &mut *(l.0 as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == 0 {
                return BOOL(1);
            }
            let Some(exe) = util::process_path(pid) else { return BOOL(1) };
            let kind = {
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(h, &mut buf) as usize;
                if n == 0 {
                    None
                } else {
                    let title = String::from_utf16_lossy(&buf[..n]);
                    match_dock_tool_title(&title, &exe)
                }
            };
            if let Some(k) = kind {
                let vis = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
                let mut rc = RECT::default();
                let _ = GetWindowRect(h, &mut rc);
                if (rc.right - rc.left) >= 120 && (rc.bottom - rc.top) >= 120 {
                    ctx.out.push((k, h, rc, vis));
                }
            }
            BOOL(1)
        }
        let mut ctx = Ctx { out: vec![] };
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));

        let mut by_kind: HashMap<DockToolKind, (HWND, RECT, bool)> = HashMap::new();
        for (k, h, rc, vis) in ctx.out {
            match by_kind.get(&k) {
                Some((_, _, true)) if !vis => {}
                _ => {
                    by_kind.insert(k, (h, rc, vis));
                }
            }
        }
        if let Ok(map) = tracked_windows().lock() {
            for (&k, tr) in map.iter() {
                if by_kind.contains_key(&k) {
                    continue;
                }
                let h = HWND(tr.hwnd as *mut _);
                if IsWindow(Some(h)).as_bool() {
                    let vis = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
                    let mut rc = RECT::default();
                    if GetWindowRect(h, &mut rc).is_ok() && (rc.right - rc.left) >= 120 {
                        by_kind.insert(k, (h, rc, vis));
                    }
                }
            }
        }
        by_kind.into_iter().map(|(k, (h, rc, vis))| (k, h, rc, vis)).collect()
    }
}

pub fn find_careyclash_tray(st: &State) -> Option<tray::Icon> {
    st.tray
        .iter()
        .find(|t| {
            let tip = t.tip.to_lowercase();
            let key = t.pin_key.to_lowercase();
            tip.contains("careyclash") || key.contains("careyclash")
        })
        .cloned()
}

pub fn find_careyclash_app_id(st: &State) -> Option<String> {
    st.apps
        .iter()
        .find(|a| a.name.to_lowercase().contains("careyclash") || a.target.to_lowercase().ends_with("careyclash.exe"))
        .map(|a| a.id.clone())
}

pub fn open_dock_tool(
    kind: DockToolKind,
    anchor: AnchorPx,
    front: isize,
) {
    util::thread("dock-tool-open", move || {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;

        let before = find_all_dock_tool_windows();
        let existing = before.iter().find(|(k, _, _, _)| *k == kind).copied();

        if let Some((_, hwnd, _, true)) = existing {
            {
                let h = hwnd.0 as isize;
                if front == h {
                    smooth_platform::wins::minimize(h);
                } else {
                    smooth_platform::wins::activate(h);
                }
                return;
            }
        }

        let work_w = (anchor.work_right - anchor.work_left).max(640);
        let full_top = anchor.work_top + 6;
        let full_bottom = (anchor.bar_top - 10).max(full_top + 420);
        let full_h = (full_bottom - full_top).max(420);

        let mut target: Option<HWND> = existing.map(|(_, h, _, _)| h);
        let mut freshly_opened = false;

        if target.is_none() {
            freshly_opened = true;
            spawn_dock_web(kind, kind.natural_width().min(work_w - 24), full_h);
            for _ in 0..70 {
                std::thread::sleep(Duration::from_millis(75));
                let now = find_all_dock_tool_windows();
                if let Some((_, h, _, _)) = now.into_iter().find(|(k, _, _, vis)| *k == kind && *vis) {
                    target = Some(h);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(90));
        }

        let Some(hwnd) = target else { return };

        unsafe {
            if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                std::thread::sleep(Duration::from_millis(50));
            }
            let can_resize = |_: DockToolKind, h: HWND| (GetWindowLongW(h, GWL_STYLE) & WS_THICKFRAME.0 as i32) != 0;

            let mut cur_rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut cur_rc);
            let cur_w = (cur_rc.right - cur_rc.left).max(300);
            let cur_h = (cur_rc.bottom - cur_rc.top).max(300);
            let target_w = if freshly_opened || cur_w >= work_w - 40 {
                kind.natural_width().min(work_w - 24)
            } else {
                cur_w.clamp(420, work_w - 24)
            };
            let target_h = if can_resize(kind, hwnd) { full_h } else { cur_h.min(full_h) };

            let w = target_w.min(work_w - 16);
            let h = target_h;
            let x = (anchor.icon_cx - w / 2).clamp(anchor.work_left + 8, (anchor.work_right - w - 8).max(anchor.work_left + 8));
            let y = if can_resize(kind, hwnd) { full_top } else { (full_bottom - h).max(full_top) };
            let flags = SWP_SHOWWINDOW | if can_resize(kind, hwnd) { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), x, y, w, h, flags);
            if let Ok(mut map) = tracked_windows().lock() {
                map.insert(kind, TrackedWin { hwnd: hwnd.0 as isize });
            }
            smooth_platform::wins::activate(hwnd.0 as isize);
        }
    });
}

#[derive(Clone, Debug)]
pub enum DockItem {
    App(String),
    CareyClash,
    AiUsage,
}

fn is_electron_wrapper(name: &str, target: &str) -> bool {
    let low_name = name.trim().to_lowercase();
    let low_target = target.to_lowercase();
    low_name == "electron"
        || low_target.ends_with("\\electron.exe")
        || low_target == "electron.exe"
        || low_target.contains("\\electron\\dist\\electron.exe")
}

fn is_t3_like(name: &str, id: &str, target: &str) -> bool {
    if is_electron_wrapper(name, target) {
        return false;
    }
    let ln = name.trim().to_lowercase();
    let li = id.to_lowercase();
    let lt = target.to_lowercase();
    if ln.contains("uninstall") || ln.contains("卸载") || lt.contains("unins") {
        return false;
    }
    ln == "t3"
        || ln.starts_with("t3 ")
        || ln.contains("t3 code")
        || ln.contains("t3code")
        || li == "com.t3tools.t3code"
        || lt.ends_with("t3 code (beta).exe")
        || lt.ends_with("t3 code.exe")
        || lt.ends_with("\\t3.exe")
}

pub fn discover_t3_on_disk() -> Option<String> {
    static FOUND: OnceLock<Option<String>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
                candidates.push(la.join(r"Programs\t3code\T3 Code (Beta).exe"));
                candidates.push(la.join(r"Programs\t3code\T3 Code.exe"));
                candidates.push(la.join(r"Programs\T3 Code\T3 Code.exe"));
                candidates.push(la.join(r"Programs\T3 Code (Beta)\T3 Code (Beta).exe"));
                candidates.push(la.join(r"t3code\T3 Code (Beta).exe"));
                candidates.push(la.join(r"t3code\T3 Code.exe"));
            }
            if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
                candidates.push(pf.join(r"T3 Code\T3 Code.exe"));
                candidates.push(pf.join(r"T3 Code (Beta)\T3 Code (Beta).exe"));
            }
            for p in candidates {
                if p.is_file() {
                    return Some(p.to_string_lossy().into_owned());
                }
            }
            let mut lnk_dirs = Vec::new();
            if let Some(ap) = std::env::var_os("APPDATA").map(PathBuf::from) {
                lnk_dirs.push(ap.join(r"Microsoft\Windows\Start Menu\Programs"));
            }
            if let Some(up) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                lnk_dirs.push(up.join("Desktop"));
            }
            for dir in lnk_dirs {
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                            let n = e.file_name().to_string_lossy().to_lowercase();
                            if (n.contains("t3 code") || n.starts_with("t3 ")) && !n.contains("uninstall") && !n.contains("卸载") {
                                if let Some((target, has_args)) = resolve_lnk_with_args(&p) {
                                    let lt = target.to_string_lossy().to_lowercase();
                                    if !lt.ends_with("\\electron.exe") || has_args {
                                        return Some(p.to_string_lossy().into_owned());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            None
        })
        .clone()
}

fn is_game_like(name: &str, id: &str, target: &str) -> bool {
    let ln = name.to_lowercase();
    let li = id.to_lowercase();
    let lt = target.to_lowercase();
    if ln.contains("uninstall") || ln.contains("卸载") || lt.contains("unins") {
        return false;
    }
    const GAME_KW: &[&str] = &[
        "steam", "epic games", "wegame", "riot client", "拳头客户端",
        "league of legends", "英雄联盟", "云顶之弈", "teamfight tactics",
        "valorant", "无畏契约", "原神", "genshin", "星穹铁道", "star rail",
        "绝区零", "zenless", "鸣潮", "wuthering", "永劫无间", "naraka",
        "黑神话", "black myth", "battle.net", "战网", "ubisoft", "ea app",
        "gog galaxy", "minecraft", "roblox", "穿越火线", "地下城与勇士",
        "dota 2", "counter-strike", "pubg", "apex legends",
    ];
    const GAME_EXE: &[&str] = &[
        "steam.exe", "epicgameslauncher.exe", "wegame.exe", "wegamelauncher.exe",
        "riotclientservices.exe", "riotclientux.exe", "leagueclient.exe",
        "leagueclientux.exe", "league of legends.exe", "valorant.exe",
        "yuanshen.exe", "genshinimpact.exe", "starrail.exe",
        "zenlesszonezero.exe", "battle.net.exe", "tgp_daemon.exe",
    ];
    const GAME_DIR: &[&str] = &[
        "\\steamapps\\common\\", "\\wegameapps\\", "\\riot games\\",
        "\\epic games\\", "\\tencent games\\", "\\英雄联盟\\",
    ];
    if id.starts_with("steam:") {
        return true;
    }
    if GAME_KW.iter().any(|k| ln.contains(k) || li.contains(k)) {
        return true;
    }
    if !lt.is_empty() && (GAME_EXE.iter().any(|e| lt.ends_with(e)) || GAME_DIR.iter().any(|d| lt.contains(d))) {
        return true;
    }
    false
}

fn match_score(app: &InstalledApp, keywords: &[&str], exe_hints: &[&str]) -> bool {
    let name = app.name.to_lowercase();
    let target = app.target.to_lowercase();
    let id = app.id.to_lowercase();
    if name.contains("uninstall") || name.contains("卸载") || target.contains("unins") {
        return false;
    }
    if is_electron_wrapper(&app.name, &app.target) {
        return false;
    }
    if keywords.iter().any(|k| name.contains(k) || id.contains(k)) {
        return true;
    }
    if !target.is_empty() && exe_hints.iter().any(|e| target.ends_with(e)) {
        return true;
    }
    false
}

fn find_one(apps: &[InstalledApp], seen: &mut HashSet<String>, rules: &[(&[&str], &[&str])]) -> Vec<DockItem> {
    let mut out = Vec::new();
    for (kw, exes) in rules {
        if let Some(a) = apps.iter().find(|a| !seen.contains(&a.id) && match_score(a, kw, exes)) {
            seen.insert(a.id.clone());
            out.push(DockItem::App(a.id.clone()));
        }
    }
    out
}

pub fn is_ai_app_id(st: &State, id: &str) -> bool {
    let name = st.app_name(id).to_lowercase();
    let low_id = id.to_lowercase();
    let target = st.app(id).map(|a| a.target.as_str()).unwrap_or("");
    is_t3_like(&name, &low_id, target)
        || low_id.ends_with("t3 code (beta).exe")
        || low_id.ends_with("t3 code.exe")
        || name.contains("antigravity")
        || name.contains("gemini")
        || name.contains("chatgpt")
        || name.contains("careydock")
        || low_id.contains("antigravity")
}

fn pick_canonical_t3(st: &State, monitor: isize, seen: &mut HashSet<String>) -> Option<String> {
    let running_tasks = st.tasks_on(monitor);
    for a in &st.apps {
        if is_electron_wrapper(&a.name, &a.target) {
            seen.insert(a.id.clone());
        }
    }
    let tier1 = running_tasks
        .iter()
        .find(|t| {
            if t.windows.is_empty() {
                return false;
            }
            let name = st.app_name(&t.id);
            let target = st.app(&t.id).map(|a| a.target.as_str()).unwrap_or("");
            let exe = st.wins.iter().find(|w| t.windows.contains(&w.hwnd)).map(|w| w.exe.as_str()).unwrap_or(target);
            is_t3_like(&name, &t.id, exe)
        })
        .map(|t| t.id.clone());

    let tier2 = st
        .apps
        .iter()
        .find(|a| a.id.eq_ignore_ascii_case("com.t3tools.t3code") && !is_electron_wrapper(&a.name, &a.target))
        .or_else(|| {
            st.apps.iter().find(|a| {
                let lt = a.target.to_lowercase();
                lt.ends_with("t3 code (beta).exe") || lt.ends_with("t3 code.exe") || lt.ends_with("\\t3.exe")
            })
        })
        .or_else(|| st.apps.iter().find(|a| is_t3_like(&a.name, &a.id, &a.target)))
        .map(|a| a.id.clone());

    let chosen = tier1.or(tier2).or_else(discover_t3_on_disk);
    if let Some(ref id) = chosen {
        seen.insert(id.clone());
        for a in &st.apps {
            if is_t3_like(&a.name, &a.id, &a.target) {
                seen.insert(a.id.clone());
            }
        }
        for t in &running_tasks {
            let name = st.app_name(&t.id);
            let target = st.app(&t.id).map(|a| a.target.as_str()).unwrap_or("");
            let exe = st.wins.iter().find(|w| t.windows.contains(&w.hwnd)).map(|w| w.exe.as_str()).unwrap_or(target);
            if is_t3_like(&name, &t.id, exe) {
                seen.insert(t.id.clone());
            }
        }
    }
    chosen
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ChatClient {
    Weixin,
    WeChat,
    Work,
}

fn chat_client(name: &str, id: &str, target: &str) -> Option<ChatClient> {
    // Match the executable itself, never a parent directory shared with helpers.
    fn client(s: &str) -> Option<ChatClient> {
        let s = s.trim().to_ascii_lowercase();
        match s.strip_suffix(".exe").unwrap_or(&s) {
            "weixin" | "微信" => Some(ChatClient::Weixin),
            "wechat" => Some(ChatClient::WeChat),
            "wxwork" | "企业微信" | "wecom" | "wechatwork" | "wechat work" => Some(ChatClient::Work),
            _ => None,
        }
    }
    let file = |s: &str| s.rsplit(['\\', '/']).next().and_then(client);
    if [name, id, target].into_iter().any(|s| {
        let s = s.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
        ["卸载", "unins", "开发者工具", "devtools", "developer tools"].iter().any(|k| s.contains(k))
    }) {
        return None;
    }
    file(target).or_else(|| file(id)).or_else(|| client(name)).or_else(|| {
        // Package IDs and qualified display names, e.g. Tencent.Weixin_123!App.
        // Do not split executable paths into tokens or match 微信 inside 企业微信.
        let package = || id.split(['.', '_', '!', '-']).find_map(client);
        name.split([' ', '-', '(', ')', '（', '）']).find_map(client)
            .or_else(|| if id.contains(['\\', '/']) { None } else { package() })
    })
}

fn chat_items(st: &State, monitor: isize, seen: &mut HashSet<String>) -> Vec<DockItem> {
    // A running window can have a different ID from its Start menu shortcut.
    // Keep its actionable task ID, and only fall back to a shortcut for idle clients.
    let mut clients = std::collections::BTreeMap::<ChatClient, Vec<DockItem>>::new();
    for task in st.tasks_on(monitor) {
        if task.windows.is_empty() {
            continue;
        }
        let exe = st.wins.iter().find(|w| task.windows.contains(&w.hwnd)).map_or("", |w| w.exe.as_str());
        if let Some(kind) = chat_client(&st.app_name(&task.id), &task.id, exe) {
            let items = clients.entry(kind).or_default();
            if seen.insert(task.id.clone()) {
                items.push(DockItem::App(task.id));
            }
        }
    }
    for app in &st.apps {
        if let Some(kind) = chat_client(&app.name, &app.id, &app.target) {
            clients.entry(kind).or_insert_with(|| {
                if seen.insert(app.id.clone()) { vec![DockItem::App(app.id.clone())] } else { vec![] }
            });
        }
    }
    clients.into_values().flatten().collect()
}

fn auto_items_for_slot(st: &State, monitor: isize, slot: Island, seen: &mut HashSet<String>) -> Vec<DockItem> {
    let apps = &st.apps;
    match slot {
        Island::DeskAi => {
            let mut ai = Vec::new();
            if let Some(t3_id) = pick_canonical_t3(st, monitor, seen) {
                ai.push(DockItem::App(t3_id));
            }
            ai.extend(find_one(
                apps,
                seen,
                &[
                    (&["gemini"], &["gemini.exe"]),
                    (&["antigravity"], &["antigravity.exe"]),
                    (&["chatgpt"], &["chatgpt.exe"]),
                ],
            ));
            ai
        }
        Island::DeskChat => chat_items(st, monitor, seen),
        Island::DeskWeb => find_one(
            apps,
            seen,
            &[
                (&["microsoft edge"], &["msedge.exe"]),
                (&["google chrome", "谷歌浏览器"], &["chrome.exe"]),
                (&["firefox"], &["firefox.exe"]),
                (&["360极速浏览器", "360 极速浏览器", "360chromex"], &["360chromex.exe"]),
            ],
        ),
        Island::DeskCloud => find_one(
            apps,
            seen,
            &[
                (&["115", "115网盘", "115生活", "115浏览器"], &["115chrome.exe", "115.exe", "115pc.exe"]),
                (&["百度网盘", "baidunetdisk"], &["baidunetdisk.exe"]),
                (&["google drive"], &["googledrivefs.exe"]),
            ],
        ),
        Island::DeskMedia => find_one(
            apps,
            seen,
            &[
                (&["咕噜咕噜", "gulugulu", "哔哩哔哩", "bilibili"], &["gulugulu.exe", "bilibili.exe"]),
                (&["优酷", "youku"], &["youkumedia.exe", "youkudesktop.exe", "youku.exe"]),
                (&["腾讯视频", "qqlive"], &["qqlive.exe"]),
                (&["爱奇艺", "iqiyi"], &["qyclient.exe", "iqiyi.exe"]),
                (&["网易云音乐", "qq音乐", "酷狗", "汽水音乐"], &["cloudmusic.exe", "qqmusic.exe", "kugou.exe", "sodamusic.exe"]),
            ],
        ),
        Island::DeskGames => {
            let mut games = find_one(
                apps,
                seen,
                &[
                    (&["steam"], &["steam.exe"]),
                    (&["epic games"], &["epicgameslauncher.exe"]),
                    (&["wegame"], &["wegame.exe", "wegamelauncher.exe"]),
                    (&["英雄联盟", "league of legends"], &["leagueclient.exe", "leagueclientux.exe", "league of legends.exe"]),
                    (&["云顶之弈", "teamfight tactics"], &[]),
                    (&["riot client", "拳头客户端"], &["riotclientservices.exe", "riotclientux.exe"]),
                ],
            );
            for a in apps {
                if !seen.contains(&a.id) && is_game_like(&a.name, &a.id, &a.target) {
                    seen.insert(a.id.clone());
                    games.push(DockItem::App(a.id.clone()));
                }
            }
            for t in st.tasks_on(monitor) {
                if t.windows.is_empty() || seen.contains(&t.id) {
                    continue;
                }
                let name = st.app_name(&t.id);
                let exe = st.wins.iter().find(|w| t.windows.contains(&w.hwnd)).map(|w| w.exe.as_str()).unwrap_or("");
                if is_game_like(&name, &t.id, exe) {
                    seen.insert(t.id.clone());
                    games.push(DockItem::App(t.id));
                }
            }
            games
        }
        _ => vec![],
    }
}

/// Returns the effective app IDs currently shown in a user category (used by Settings -> 分类与图标).
pub fn effective_category_apps(st: &State, slot: Island) -> Vec<String> {
    island_items(st, st.monitor, slot)
        .into_iter()
        .filter_map(|it| match it {
            DockItem::App(id) => Some(id),
            _ => None,
        })
        .collect()
}

fn compute_all_island_items(st: &State, monitor: isize) -> HashMap<Island, Vec<DockItem>> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut map: HashMap<Island, Vec<DockItem>> = HashMap::new();

    // The idle pill already toggles Explorer when the Files companion is off.
    if explorer_in_pill(st) {
        seen.insert(smooth_core::tasks::EXPLORER.into());
    }
    // Always hide bare Electron wrapper shortcuts
    for a in &st.apps {
        if is_electron_wrapper(&a.name, &a.target) {
            seen.insert(a.id.clone());
        }
    }

    // 1. User-configured categories (customized lists first so user choices take top priority!)
    for cat in &st.cfg.bar.categories {
        if !cat.enabled {
            map.insert(cat.slot, vec![]);
            continue;
        }
        if cat.customized {
            let mut list = Vec::new();
            for id in &cat.apps {
                if seen.insert(id.clone()) {
                    list.push(DockItem::App(id.clone()));
                }
            }
            map.insert(cat.slot, list);
        }
    }
    for cat in &st.cfg.bar.categories {
        if cat.enabled && !cat.customized {
            let list = auto_items_for_slot(st, monitor, cat.slot, &mut seen);
            map.insert(cat.slot, list);
        }
    }

    // 2. DeskWork (Carey series on bar): ONLY CareyClash + AI Usage (CareyDock/Workbench/MediaDock live inside "问候语"!)
    map.insert(Island::DeskWork, vec![DockItem::CareyClash, DockItem::AiUsage]);

    // 3. Apps: other currently running open windows not already in any category box
    let mut others = Vec::new();
    for t in st.tasks_on(monitor) {
        if t.windows.is_empty() || seen.contains(&t.id) {
            continue;
        }
        let name = st.app_name(&t.id).to_lowercase();
        let exe = st.wins.iter().find(|w| t.windows.contains(&w.hwnd)).map(|w| w.exe.to_lowercase()).unwrap_or_default();
        if name.contains("careyclash") || exe.ends_with("careyclash.exe") {
            seen.insert(t.id);
            continue;
        }
        if seen.insert(t.id.clone()) {
            others.push(DockItem::App(t.id));
        }
    }
    map.insert(Island::Apps, others);

    map
}

fn explorer_in_pill(st: &State) -> bool {
    !(st.cfg.tools.use_carey_files && st.files_available)
        && st.cfg.bar.order.contains(&Island::Pill)
        && matches!(st.pill(), crate::state::Pill::Idle)
}

fn state_sig(st: &State, monitor: isize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    monitor.hash(&mut h);
    explorer_in_pill(st).hash(&mut h);
    st.apps.len().hash(&mut h);
    if let Some(first) = st.apps.first() {
        first.id.hash(&mut h);
    }
    if let Some(last) = st.apps.last() {
        last.id.hash(&mut h);
    }
    st.tasks.len().hash(&mut h);
    for t in &st.tasks {
        if !t.windows.is_empty() {
            t.id.hash(&mut h);
            t.windows.len().hash(&mut h);
        }
    }
    // Include categories config so edits in Settings -> 分类与图标 take effect instantaneously!
    st.cfg.bar.categories.len().hash(&mut h);
    for cat in &st.cfg.bar.categories {
        cat.slot.hash(&mut h);
        cat.enabled.hash(&mut h);
        cat.customized.hash(&mut h);
        cat.apps.len().hash(&mut h);
        for a in &cat.apps {
            a.hash(&mut h);
        }
    }
    h.finish()
}

pub fn island_items(st: &State, monitor: isize, kind: Island) -> Vec<DockItem> {
    thread_local! {
        static CACHE: RefCell<(u64, HashMap<Island, Vec<DockItem>>)> = RefCell::new((0, HashMap::new()));
    }
    let sig = state_sig(st, monitor);
    CACHE.with_borrow_mut(|(old_sig, map)| {
        if *old_sig != sig || map.is_empty() {
            *map = compute_all_island_items(st, monitor);
            *old_sig = sig;
        }
        map.get(&kind).cloned().unwrap_or_default()
    })
}

// =========================================================================
// Shell Link Resolver & Recently Visited Folders
// =========================================================================
fn resolve_lnk_with_args(lnk: &Path) -> Option<(PathBuf, bool)> {
    unsafe {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        let mut fd = Default::default();
        link.GetPath(&mut buf, &mut fd, 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..len]);
        let p = PathBuf::from(s);
        if !p.exists() {
            return None;
        }
        let mut abuf = [0u16; 520];
        let has_args = link.GetArguments(&mut abuf).is_ok() && abuf.iter().take_while(|&&c| c != 0).any(|&c| c > 32);
        Some((p, has_args))
    }
}

fn resolve_lnk_target(lnk: &Path) -> Option<PathBuf> {
    resolve_lnk_with_args(lnk).map(|(p, _)| p)
}

pub fn recent_folders() -> Vec<(String, String)> {
    thread_local! {
        static CACHE: RefCell<(Option<Instant>, Vec<(String, String)>)> = const { RefCell::new((None, Vec::new())) };
    }
    CACHE.with_borrow_mut(|(at, list)| {
        if at.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) && !list.is_empty() {
            return list.clone();
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<(String, String)> = Vec::new();
        let push_dir = |p: &Path, seen: &mut HashSet<String>, out: &mut Vec<(String, String)>| {
            if !p.is_dir() {
                return;
            }
            let full = p.to_string_lossy().trim_end_matches('\\').to_string();
            if full.len() < 3 {
                return;
            }
            let key = full.to_lowercase();
            if !seen.insert(key) {
                return;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| full.clone());
            out.push((name, full));
        };

        if let Some(roaming) = std::env::var_os("APPDATA") {
            let recent_dir = PathBuf::from(roaming).join(r"Microsoft\Windows\Recent");
            if let Ok(rd) = std::fs::read_dir(&recent_dir) {
                let mut lnks: Vec<(std::time::SystemTime, PathBuf)> = rd
                    .flatten()
                    .filter_map(|e| {
                        let p = e.path();
                        if p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")) {
                            let m = e.metadata().ok()?.modified().ok()?;
                            Some((m, p))
                        } else {
                            None
                        }
                    })
                    .collect();
                lnks.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, lnk) in lnks.into_iter().take(48) {
                    if out.len() >= 8 {
                        break;
                    }
                    if let Some(target) = resolve_lnk_target(&lnk) {
                        if target.is_dir() {
                            push_dir(&target, &mut seen, &mut out);
                        } else if let Some(parent) = target.parent() {
                            push_dir(parent, &mut seen, &mut out);
                        }
                    }
                }
            }
        }

        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            for sub in ["Desktop", "Downloads", "Documents"] {
                if out.len() >= 10 {
                    break;
                }
                push_dir(&home.join(sub), &mut seen, &mut out);
            }
        }

        *at = Some(Instant::now());
        *list = out.clone();
        out
    })
}

pub fn is_non_c_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') && !b[0].eq_ignore_ascii_case(&b'c')
}

fn drive_tag(p: &str) -> String {
    if p.len() >= 2 { p[..2].to_uppercase() } else { String::new() }
}

fn store_file() -> PathBuf {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(util::data_dir);
    let desk_dir = roaming.join("CareyDesk");
    let desk_file = desk_dir.join("ai-folders.json");
    if !desk_file.exists() {
        let legacy = roaming.join("CareyShell").join("ai-folders.json");
        if legacy.exists() {
            let _ = std::fs::create_dir_all(&desk_dir);
            let _ = std::fs::copy(&legacy, &desk_file);
        }
    }
    desk_file
}

fn load_registered() -> Vec<RegisteredFolder> {
    let Ok(text) = std::fs::read_to_string(store_file()) else { return Vec::new() };
    serde_json::from_str::<FolderStore>(&text).map(|s| s.folders).unwrap_or_default()
}

fn save_registered(list: &[RegisteredFolder]) {
    let path = store_file();
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let store = FolderStore { folders: list.to_vec() };
    if let Ok(text) = serde_json::to_string_pretty(&store) {
        let _ = std::fs::write(&path, text);
    }
}

fn has_ai_marker(dir: &Path) -> bool {
    const MARKERS: &[&str] = &[".carey-ai.json", "AGENTS.md", "CLAUDE.md", "GEMINI.md", ".t3", ".cursorrules"];
    MARKERS.iter().any(|m| dir.join(m).exists())
}

fn skip_dir_name(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('$') || matches!(name, "System Volume Information" | "Windows" | "Program Files" | "Program Files (x86)" | "ProgramData" | "Recovery" | "Config.Msi" | "node_modules" | "SteamLibrary" | "Epic Games" | "WeGameApps")
}

pub fn scan_ai_folders() -> Vec<AiFolder> {
    let mut map: HashMap<String, (u8, AiFolder)> = HashMap::new();
    let mut insert = |raw_path: String, name: String, source: &str, prio: u8| {
        let clean = raw_path.trim_end_matches(['\\', '/']).to_string();
        if !is_non_c_drive(&clean) { return; }
        let p = Path::new(&clean);
        if !p.is_dir() { return; }
        let key = clean.to_lowercase();
        let display_name = if name.is_empty() { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| clean.clone()) } else { name };
        let entry = AiFolder { path: clean.clone(), name: display_name, drive: drive_tag(&clean), source: source.into() };
        match map.get(&key) {
            Some((old_p, _)) if *old_p >= prio => {}
            _ => { map.insert(key, (prio, entry)); }
        }
    };
    for r in load_registered() {
        let src = if r.source.is_empty() { "AI 登记" } else { &r.source };
        insert(r.path, r.name, src, 3);
    }
    for letter in b'D'..=b'Z' {
        let root_str = format!("{}:\\", letter as char);
        let root = Path::new(&root_str);
        if !root.is_dir() { continue; }
        let Ok(top_rd) = std::fs::read_dir(root) else { continue };
        for top_ent in top_rd.flatten().take(80) {
            let top_path = top_ent.path();
            if !top_path.is_dir() { continue; }
            let top_name = top_ent.file_name().to_string_lossy().into_owned();
            if skip_dir_name(&top_name) { continue; }
            if has_ai_marker(&top_path) {
                insert(top_path.to_string_lossy().into_owned(), top_name, "AI 创建", 2);
                continue;
            }
            let Ok(sub_rd) = std::fs::read_dir(&top_path) else { continue };
            for sub_ent in sub_rd.flatten().take(60) {
                let sub_path = sub_ent.path();
                if !sub_path.is_dir() { continue; }
                let sub_name = sub_ent.file_name().to_string_lossy().into_owned();
                if skip_dir_name(&sub_name) { continue; }
                if has_ai_marker(&sub_path) {
                    insert(sub_path.to_string_lossy().into_owned(), sub_name, "AI 创建", 2);
                }
            }
        }
    }
    let mut out: Vec<(u8, AiFolder)> = map.into_values().collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    out.into_iter().map(|(_, f)| f).collect()
}

pub fn spawn_folder_scan(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-folders", move || {
        link.send(Msg::AiFolders(scan_ai_folders()));
    });
}

pub fn start_registration_server(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-http", move || {
        let Ok(listener) = TcpListener::bind("127.0.0.1:47890") else { return };
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 8192];
            let Ok(n) = s.read(&mut buf) else { continue };
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            if first_line.starts_with("GET /api/ai-folders") {
                let body = serde_json::json!({ "ok": true, "folders": scan_ai_folders() }).to_string();
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
                let _ = s.write_all(resp.as_bytes());
                continue;
            }
            if first_line.starts_with("POST /api/ai-folders/register") {
                let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("").trim();
                let parsed = serde_json::from_str::<serde_json::Value>(body_str).ok();
                let raw_path = parsed.as_ref().and_then(|v| v.get("path")).and_then(|v| v.as_str()).unwrap_or("");
                if !is_non_c_drive(raw_path) || !Path::new(raw_path).is_dir() {
                    let body = r#"{"ok":false,"error":"path must be an existing non-C: directory"}"#;
                    let resp = format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
                    let _ = s.write_all(resp.as_bytes());
                    continue;
                }
                let name = parsed.as_ref().and_then(|v| v.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let source = parsed.as_ref().and_then(|v| v.get("source")).and_then(|v| v.as_str()).unwrap_or("AI 创建").to_string();
                let mut list = load_registered();
                list.retain(|item| !item.path.eq_ignore_ascii_case(raw_path));
                list.insert(0, RegisteredFolder { path: raw_path.to_string(), name, source });
                save_registered(&list);
                link.send(Msg::AiFolders(scan_ai_folders()));
                let body = r#"{"ok":true}"#;
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
                let _ = s.write_all(resp.as_bytes());
                continue;
            }
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    });
}

pub fn start_projects_sync(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-projects", move || loop {
        if let Some(root) = smooth_platform::agents::root() {
            let list = smooth_platform::agents::read_projects_and_threads(&root);
            link.send(Msg::AiProjects(list));
        }
        std::thread::sleep(Duration::from_secs(12));
    });
}

pub fn clash_exe(path: &str) -> bool {
    Path::new(path).file_name().is_some_and(|n| n.eq_ignore_ascii_case("CareyClash.exe"))
}

fn clash_title(title: &str) -> bool {
    title == "CareyClash" || title.starts_with("CareyClash v")
}

pub fn clash_notice(h: isize) -> bool {
    let title = smooth_platform::wins::title(h);
    title.starts_with("CareyClash ") && !clash_title(&title)
}

pub fn clash_main() -> Option<isize> {
    use smooth_platform::wins;
    crate::desktop::top_windows().into_iter().find(|&h| {
        if !clash_title(&wins::title(h)) { return false; }
        let mut buf = [0u16; 128];
        let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(util::hwnd(h), &mut buf) };
        String::from_utf16_lossy(&buf[..n as usize]).starts_with("HwndWrapper")
            && util::process_path(wins::pid(util::hwnd(h))).is_some_and(|p| clash_exe(&p))
    })
}

pub fn toggle_clash(anchor: AnchorPx, icon: Option<tray::Icon>, app: Option<String>, down: Instant, front: isize) {
    use smooth_platform::wins;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::Win32::Foundation::{WPARAM, LPARAM};
    // Serialize tray toggles. No delayed SW_SHOW or focus retry after a user has dismissed the popup.
    static LOCK: Mutex<()> = Mutex::new(());
    util::thread("clash-toggle", move || {
        let Ok(_guard) = LOCK.lock() else { return };
        let main = clash_main();
        if let Some(h) = main {
            if crate::desktop::visible(h) {
                // WPF's OnClosing cancels close and calls Hide(), including for a pinned window.
                unsafe { let _ = PostMessageW(Some(util::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                return;
            }
            if wins::just_hidden(h, down) || front == h && !unsafe { IsIconic(util::hwnd(h)).as_bool() } {
                return;
            }
        }
        write_clash_anchor(anchor);
        if let Some(h) = main.filter(|&h| unsafe { IsIconic(util::hwnd(h)).as_bool() }) {
            wins::activate(h);
        } else if let Some(t) = icon.filter(|t| util::process_path(tray::owner_pid(t)).is_some_and(|p| clash_exe(&p))) {
            tray::click(&t, tray::Click::Left, anchor.icon_cx, anchor.bar_top);
        } else if let Some(h) = main {
            unsafe { let _ = ShowWindowAsync(util::hwnd(h), SW_SHOW); }
        } else if let Some(id) = app {
            smooth_platform::apps::launch(&id, false);
        } else if let Some(dir) = std::env::var_os("ProgramFiles") {
            let p = PathBuf::from(dir).join("CareyClash").join("CareyClash.exe");
            if p.is_file() { let _ = Command::new(p).spawn(); }
        }
        for _ in 0..35 {
            std::thread::sleep(Duration::from_millis(40));
            let Some(h) = main.or_else(clash_main) else { continue };
            if wins::just_hidden(h, Instant::now()) { return; }
            if !crate::desktop::visible(h) { continue; }
            unsafe {
                let mut r = windows::Win32::Foundation::RECT::default();
                let w = util::hwnd(h);
                if GetWindowRect(w, &mut r).is_err() { return; }
                let width = r.right - r.left;
                let x = (anchor.icon_cx - width / 2).clamp(anchor.work_left + 8, (anchor.work_right - width - 8).max(anchor.work_left + 8));
                let y = (anchor.bar_top - (r.bottom - r.top) - 10).max(anchor.work_top + 8);
                let _ = SetWindowPos(w, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                if crate::desktop::visible(h) { wins::front(h); }
            }
            return;
        }
    });
}

#[test]
fn clash_main_excludes_notices_and_service() {
    assert!(clash_title("CareyClash"));
    assert!(clash_title("CareyClash v1.03 · Pro"));
    assert!(!clash_title("CareyClash 网络提醒"));
    assert!(!clash_exe("CareyClashService.exe"));
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeStatus {
    pub lang: String,
    pub chinese: bool,
    pub full_shape: bool,
    pub cn_punct: bool,
    pub caps_lock: bool,
}

const WM_IME_CONTROL: u32 = 0x0283;
const IMC_GETCONVERSIONMODE: usize = 0x0001;
const IMC_SETCONVERSIONMODE: usize = 0x0002;
const IMC_GETOPENSTATUS: usize = 0x0005;
const IME_CMODE_NATIVE: usize = 0x0001;
const IME_CMODE_FULLSHAPE: usize = 0x0008;
const IME_CMODE_SYMBOL: usize = 0x0400;

pub fn set_system_ime_bar_hidden(hide: bool) {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, r"Software\Microsoft\CTF\LangBar", "ShowStatus", if hide { 3 } else { 4 });
    unsafe {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::*;
        for cls in [
            windows::core::w!("CiceroUIWndFrame"),
            windows::core::w!("SoPy_Status"),
            windows::core::w!("Sogou_Status"),
            windows::core::w!("WeTypeStatusWnd"),
        ] {
            if let Ok(h) = FindWindowW(cls, PCWSTR::null()) {
                let _ = ShowWindow(h, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
    }
}

pub fn query_ime_status() -> ImeStatus {
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyState, VK_CAPITAL};
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG};

        let caps = (GetKeyState(VK_CAPITAL.0 as i32) & 1) != 0;
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return ImeStatus { lang: "英文".into(), caps_lock: caps, ..Default::default() };
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(fg, Some(&mut pid));
        let hkl = GetKeyboardLayout(tid);
        let lang_id = (hkl.0 as usize) & 0xFFFF;
        let primary = lang_id & 0x3FF;
        let lang = match primary {
            0x04 => "中文".into(),
            0x09 => "英文".into(),
            0x11 => "日文".into(),
            0x12 => "韩文".into(),
            _ => "英文".into(),
        };

        let ime_wnd = ImmGetDefaultIMEWnd(fg);
        let mut conv = 0usize;
        let mut open = 0usize;
        if !ime_wnd.0.is_null() {
            let _ = SendMessageTimeoutW(ime_wnd, WM_IME_CONTROL, WPARAM(IMC_GETCONVERSIONMODE), LPARAM(0), SMTO_ABORTIFHUNG, 80, Some(&mut conv));
            let _ = SendMessageTimeoutW(ime_wnd, WM_IME_CONTROL, WPARAM(IMC_GETOPENSTATUS), LPARAM(0), SMTO_ABORTIFHUNG, 80, Some(&mut open));
        }

        let is_zh_layout = primary == 0x04;
        let chinese = is_zh_layout && (open != 0 || (conv & IME_CMODE_NATIVE) != 0) && (conv & IME_CMODE_NATIVE) != 0;
        let full_shape = (conv & IME_CMODE_FULLSHAPE) != 0;
        let cn_punct = is_zh_layout && ((conv & IME_CMODE_SYMBOL) != 0 || chinese);

        ImeStatus { lang, chinese, full_shape, cn_punct, caps_lock: caps }
    }
}

pub fn toggle_ime_mode(mask: usize) {
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageTimeoutW, SMTO_ABORTIFHUNG};

        let fg = GetForegroundWindow();
        if fg.0.is_null() { return; }
        let ime_wnd = ImmGetDefaultIMEWnd(fg);
        if ime_wnd.0.is_null() { return; }
        let mut conv = 0usize;
        let _ = SendMessageTimeoutW(ime_wnd, WM_IME_CONTROL, WPARAM(IMC_GETCONVERSIONMODE), LPARAM(0), SMTO_ABORTIFHUNG, 80, Some(&mut conv));
        let next = conv ^ mask;
        let mut res = 0usize;
        let _ = SendMessageTimeoutW(ime_wnd, WM_IME_CONTROL, WPARAM(IMC_SETCONVERSIONMODE), LPARAM(next as isize), SMTO_ABORTIFHUNG, 80, Some(&mut res));
    }
}

pub fn toggle_ime_cn_en() { toggle_ime_mode(IME_CMODE_NATIVE); }
pub fn toggle_ime_full_shape() { toggle_ime_mode(IME_CMODE_FULLSHAPE); }
pub fn toggle_ime_punct() { toggle_ime_mode(IME_CMODE_SYMBOL); }

pub fn toggle_caps_lock() {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_CAPITAL};
        keybd_event(VK_CAPITAL.0 as u8, 0x45, Default::default(), 0);
        keybd_event(VK_CAPITAL.0 as u8, 0x45, KEYEVENTF_KEYUP, 0);
    }
}

pub fn switch_ime_layout() {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN, VK_SPACE};
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_SPACE.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_SPACE.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

pub fn start_ime_monitor(link: &Link) {
    let link = link.clone();
    util::thread("careydesk-ime", move || {
        set_system_ime_bar_hidden(true);
        let mut last = ImeStatus::default();
        let mut ticks = 0u32;
        loop {
            let now = query_ime_status();
            if now != last {
                last = now.clone();
                link.send(Msg::Ime(now));
            }
            ticks = ticks.wrapping_add(1);
            if ticks % 25 == 0 {
                set_system_ime_bar_hidden(true);
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
}

#[cfg(test)]
mod chat_tests {
    use super::*;
    use smooth_core::{config::Config, tasks::Task};
    use smooth_platform::wins::Win;

    fn state() -> State {
        State::new(Config::default(), util::SystemLook {
            dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None,
        })
    }

    fn app(id: &str, name: &str, target: &str) -> InstalledApp {
        InstalledApp { id: id.into(), name: name.into(), target: target.into(), ..Default::default() }
    }

    fn running(st: &mut State, id: &str, exe: &str) {
        let hwnd = st.wins.len() as isize + 1;
        st.wins.push(Win {
            hwnd, title: String::new(), aumid: id.into(), exe: exe.into(), pid: 1, minimized: false, monitor: st.monitor,
        });
        st.tasks.push(Task { id: id.into(), windows: vec![hwnd], pinned: false });
    }

    #[test]
    fn explorer_only_needs_a_second_slot_when_the_pill_has_another_action() {
        let mut st = state();
        running(&mut st, smooth_core::tasks::EXPLORER, "explorer.exe");
        st.files_available = false;
        assert!(effective_category_apps(&st, Island::Apps).is_empty());
        st.files_available = true;
        assert_eq!(effective_category_apps(&st, Island::Apps), [smooth_core::tasks::EXPLORER]);
        st.cfg.tools.use_carey_files = false;
        assert!(effective_category_apps(&st, Island::Apps).is_empty());
    }

    #[test]
    fn enterprise_first_does_not_take_the_personal_wechat_slot() {
        let mut st = state();
        st.apps = vec![app("work", "企业微信", ""), app("personal", "微信", "")];
        running(&mut st, "personal", "Weixin.exe");
        running(&mut st, "work", "WXWork.exe");
        assert_eq!(effective_category_apps(&st, Island::DeskChat), ["personal", "work"]);
        assert!(effective_category_apps(&st, Island::Apps).is_empty());
    }

    #[test]
    fn installed_chat_names_packages_and_executables() {
        for (id, name, target) in [
            ("new", "", "Weixin.exe"), ("old", "", r"C:\Tencent\WeChat.exe"), ("work", "", "WXWork.exe"),
            ("cn", "微信", ""), ("corp", "企业微信", ""), ("en", "WeChat", ""), ("pinyin", "Weixin", ""),
            ("Tencent.Weixin_123!App", "", ""), ("Tencent.WeChat_123!App", "", ""), ("com.tencent.WXWork", "", ""),
        ] {
            let mut st = state();
            st.apps.push(app(id, name, target));
            assert_eq!(effective_category_apps(&st, Island::DeskChat), [id], "{name} {target}");
        }
    }

    #[test]
    fn running_chat_windows_without_shortcuts_are_not_general_apps() {
        let mut st = state();
        running(&mut st, "new", r"C:\Tencent\WEIXIN.EXE");
        running(&mut st, "old", "WeChat.exe");
        running(&mut st, "work", "WXWork.exe");
        let mut chat = effective_category_apps(&st, Island::DeskChat);
        chat.sort();
        assert_eq!(chat, ["new", "old", "work"]);
        assert!(effective_category_apps(&st, Island::Apps).is_empty());
    }

    #[test]
    fn active_task_replaces_its_shortcut_without_duplicate_icons() {
        let mut st = state();
        st.apps = vec![app("shortcut", "微信", "Weixin.exe"), app("legacy", "微信", "WeChat.exe")];
        running(&mut st, "active", "Weixin.exe");
        assert_eq!(effective_category_apps(&st, Island::DeskChat), ["active", "legacy"]);
        assert!(effective_category_apps(&st, Island::Apps).is_empty());
    }

    #[test]
    fn skip_uninstallers_helpers_and_unrelated_wechat_tools() {
        let mut st = state();
        st.apps = vec![
            app("uninstall", "卸载微信", "Uninstall.exe"),
            app("dev", "微信开发者工具", "WeChatDevTools.exe"),
            app("Tencent.WeChat.DevTools", "WeChat DevTools", "tools.exe"),
            app("backup", "Backup", "BackupWeChat.exe"),
        ];
        running(&mut st, r"C:\Weixin\WeChatAppEx.exe", "WeChatAppEx.exe");
        assert!(effective_category_apps(&st, Island::DeskChat).is_empty());
    }

    #[test]
    fn manual_categories_take_precedence_over_chat_detection() {
        let mut st = state();
        st.apps = vec![app("work", "企业微信", ""), app("personal", "微信", "")];
        running(&mut st, "personal", "Weixin.exe");
        let web = st.cfg.bar.categories.iter_mut().find(|c| c.slot == Island::DeskWeb).unwrap();
        web.customized = true;
        web.apps.push("personal".into());
        assert_eq!(effective_category_apps(&st, Island::DeskWeb), ["personal"]);
        assert_eq!(effective_category_apps(&st, Island::DeskChat), ["work"]);
        let chat = st.cfg.bar.categories.iter_mut().find(|c| c.slot == Island::DeskChat).unwrap();
        chat.customized = true;
        assert!(effective_category_apps(&st, Island::DeskChat).is_empty());
    }
}
