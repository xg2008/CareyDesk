//! Music and cloud drive discovery and installs stay off the input thread. Only catalog indices cross
//! the confirmation boundary. Never build a command from a shortcut or registry text.
use crate::{
    acts::At,
    app::App,
    jobs::{self, Msg},
    state::{Act, Menu, State, What},
    ui::{g, Kind, Ui},
    views::topic,
};
use smooth_core::{
    color::{rgb, Color},
    config::Config,
    dedicated::{self, Category},
    Rect,
};
use smooth_platform::{apps, util};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};

struct CatalogApp {
    category: Category,
    name: &'static str,
    id: &'static str,
    exes: &'static str,
    relative: &'static str,
    page: &'static str,
    color: u32,
    logo: &'static str,
}
macro_rules! catalog {
    ($(($kind:ident,$name:literal,$id:literal,$exes:literal,$path:literal,$page:literal,$color:literal,$logo:literal)),+ $(,)?) => {
        const APPS:&[CatalogApp]=&[$(CatalogApp{category:Category::$kind,name:$name,id:$id,exes:$exes,relative:$path,page:$page,color:$color,logo:$logo}),+];
    };
}
catalog![
    (Music, "网易云音乐", "NetEase.CloudMusic", "cloudmusic.exe", "NetEase/CloudMusic/cloudmusic.exe", "https://music.163.com/#/download", 0xe53042, "◎"),
    (Music, "汽水音乐", "ByteDance.SodaMusic", "sodamusic.exe|soda music.exe|qishui.exe|qishuimusic.exe", "SodaMusic/SodaMusic.exe", "https://music.douyin.com/", 0x161928, "♫"),
    (Music, "QQ音乐", "Tencent.QQMusic", "qqmusic.exe", "Tencent/QQMusic/QQMusic.exe", "https://y.qq.com/download/", 0x00b781, "♪"),
    (Music, "酷狗音乐", "XPFD5W2027R92P", "kugou.exe", "KuGou/KGMusic/KuGou.exe", "https://www.kugou.com/", 0x168dfa, "K"),
    (Music, "酷我音乐", "XP8LGQXCHW003H", "kwmusic.exe|kwmusicui.exe", "kuwo/kuwomusic/9.0.0.0_W1/bin/KwMusic.exe", "https://www.kuwo.cn/down", 0xffbd26, "W"),
    (Music, "Spotify", "Spotify.Spotify", "spotify.exe", "Spotify/Spotify.exe", "https://www.spotify.com/download/windows/", 0x1ed760, ""),
    (Music, "Apple Music", "9PFHDD62MXS1", "applemusic.exe", "Apple Music/AppleMusic.exe", "https://apps.microsoft.com/detail/9pfhdd62mxs1", 0xfa365c, "♫"),
    (Music, "foobar2000", "PeterPawlowski.foobar2000", "foobar2000.exe", "foobar2000/foobar2000.exe", "https://www.foobar2000.org/download", 0x343a47, "ƒ"),
    (Music, "AIMP", "AIMP.AIMP", "aimp.exe", "AIMP/AIMP.exe", "https://www.aimp.ru/", 0xe97621, "A"),
    (Music, "Listen1", "listen1.listen1", "listen1.exe", "Programs/listen1/Listen1.exe", "https://listen1.github.io/listen1/", 0x263044, "L¹"),
    (Music, "LX Music", "lyswhut.lx-music-desktop", "lx-music-desktop.exe", "Programs/lx-music-desktop/lx-music-desktop.exe", "https://lxmusic.toside.cn/", 0x34867a, "LX"),
    (Cloud, "115生活", "115.115Life", "Life115.exe|115Life.exe|115chrome.exe|115pc.exe|115.exe", "Programs/115Life/Life115.exe", "https://115.com/product/", 0x497df3, "115"),
    (Cloud, "百度网盘", "Baidu.BaiduNetdisk", "BaiduNetdisk.exe|BaiduYunGuanjia.exe", "baidu/BaiduNetdisk/BaiduNetdisk.exe", "https://pan.baidu.com/download", 0x1579ff, "∞"),
    (Cloud, "Google Drive", "Google.GoogleDrive", "GoogleDriveFS.exe|googledrivesync.exe", "Google/Drive/GoogleDriveFS.exe", "https://www.google.com/drive/download/", 0xffffff, "△"),
    (Cloud, "OneDrive", "Microsoft.OneDrive", "OneDrive.exe", "Microsoft/OneDrive/OneDrive.exe", "https://www.microsoft.com/microsoft-365/onedrive/download", 0x116ac3, "☁"),
    (Cloud, "阿里云盘", "Alibaba.aDrive", "aDrive.exe|AliyunDrive.exe|AliyunPan.exe", "Programs/aDrive/aDrive.exe", "https://www.alipan.com/download", 0x6762e9, "✳"),
    (Cloud, "夸克网盘", "Alibaba.QuarkCloudDrive", "QuarkCloudDrive.exe|QuarkDrive.exe", "Programs/QuarkCloudDrive/QuarkCloudDrive.exe", "https://pan.quark.cn/", 0x2c67ff, "Q"),
    (Cloud, "Dropbox", "Dropbox.Dropbox", "Dropbox.exe", "Dropbox/Client/Dropbox.exe", "https://www.dropbox.com/install", 0x0866ff, ""),
    (Cloud, "坚果云", "Nutstore.Nutstore", "Nutstore.exe|NutstoreClient.exe", "Nutstore/Nutstore.exe", "https://www.jianguoyun.com/s/downloads", 0x9a602e, "坚"),
    (Cloud, "iCloud", "9PKTQ5699M62", "iCloud.exe|iCloudHome.exe|iCloudDrive.exe", "Common Files/Apple/Internet Services/iCloud.exe", "https://apps.microsoft.com/detail/9pktq5699m62", 0xe7f5ff, ""),
    (Cloud, "MEGA", "Mega.MEGASync", "MEGAsync.exe", "MEGAsync/MEGAsync.exe", "https://mega.io/desktop", 0xd92b39, "M"),
    (Cloud, "PikPak", "PIKCLOUD.PikPak", "PikPak.exe", "Programs/PikPak/PikPak.exe", "https://mypikpak.com/desktop", 0x2f71fa, "P"),
    (Cloud, "腾讯微云", "Tencent.Weiyun", "Weiyun.exe|WeiyunApp.exe|WeiyunSync.exe", "Tencent/Weiyun/Weiyun.exe", "https://www.weiyun.com/download.html", 0x1984fc, "W"),
    (Cloud, "Nextcloud", "Nextcloud.NextcloudDesktop", "Nextcloud.exe", "Nextcloud/nextcloud.exe", "https://nextcloud.com/install/", 0x0082c9, ""),
];
type Paths = [Option<String>; APPS.len()];
#[derive(Default)]
pub struct Library {
    pub paths: Paths,
    busy: Option<usize>,
    status: String,
    failed: Option<usize>,
}
fn entries(category: Category) -> impl Iterator<Item = (usize, &'static CatalogApp)> {
    APPS.iter().enumerate().filter(move |(_, p)| p.category == category)
}
impl Library {
    pub fn music_paths(&self) -> impl Iterator<Item = &String> {
        entries(Category::Music).filter_map(|(i, _)| self.paths[i].as_ref())
    }
}

pub enum Event {
    Scan(Paths),
    Status(String),
    Done(usize, Result<Paths, String>),
}
fn identify(path: &str) -> Option<usize> {
    let exe = Path::new(path).file_name()?.to_str()?;
    let (_, name) = dedicated::identify(exe)?;
    APPS.iter().position(|p| p.name == name && p.exes.split('|').any(|x| x.eq_ignore_ascii_case(exe)))
}
fn record(paths: &mut Paths, path: &str) {
    if let Some(i) = identify(path) {
        let file = Path::new(path);
        if paths[i].is_none() && file.is_absolute() && !path.starts_with(r"\\") && file.is_file() {
            paths[i] = Some(path.to_owned());
        }
    }
}
fn from_apps(list: &[apps::App]) -> Paths {
    let mut paths = Paths::default();
    for a in list {
        if a.id.contains('!') {
            if let Some((kind, name)) = dedicated::identify(&a.id).or_else(|| dedicated::identify(&a.name)) {
                if let Some((i, _)) = entries(kind).find(|(_, p)| p.name == name) {
                    paths[i] = Some(a.id.clone());
                }
            }
        } else {
            record(&mut paths, &a.target);
        }
    }
    paths
}

pub fn scan(list: &[apps::App]) -> Paths {
    let mut paths = from_apps(list);
    for e in apps::entries() {
        let icon = e.icon.split_once(',').map_or(e.icon.as_str(), |v| v.0).trim_matches('"');
        record(&mut paths, icon);
        for p in APPS.iter().filter(|p| e.name.to_lowercase().contains(&p.name.to_lowercase())) {
            for file in p.exes.split('|') {
                record(&mut paths, &Path::new(&e.place).join(file).to_string_lossy());
            }
        }
    }
    for root in ["LOCALAPPDATA", "APPDATA", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os) {
        for p in APPS {
            record(&mut paths, &Path::new(&root).join(p.relative).to_string_lossy());
        }
    }
    unsafe {
        if let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(h, &mut e);
            while ok.is_ok() {
                let n = e.szExeFile.iter().position(|v| *v == 0).unwrap_or(e.szExeFile.len());
                if identify(&String::from_utf16_lossy(&e.szExeFile[..n])).is_some() {
                    if let Some(path) = util::process_path(e.th32ProcessID) {
                        record(&mut paths, &path);
                    }
                }
                ok = Process32NextW(h, &mut e);
            }
            let _ = CloseHandle(h);
        }
    }
    paths
}
pub fn choose(c: &mut Config, path: String) {
    c.general.music_player.clone_from(&path);
    c.music.player = path;
}
pub fn default_player(st: &State) -> &str {
    let saved = if st.cfg.music.player.is_empty() { &st.cfg.general.music_player } else { &st.cfg.music.player };
    if saved.is_empty() {
        st.picker.music_paths().next().map_or("", String::as_str)
    } else {
        saved
    }
}
fn args(p: &CatalogApp) -> [&str; 10] {
    [
        "install",
        "--id",
        p.id,
        "--exact",
        "--source",
        if p.id.contains('.') { "winget" } else { "msstore" },
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]
}
fn checked_installer(bytes: &[u8], hash: &str) -> bool {
    bytes.starts_with(b"MZ") && util::sha256(bytes).eq_ignore_ascii_case(hash)
}
/// A Store listing can exist without an installer in the current region.
/// Only use a vetted NSIS build. A vendor update requires re-verification.
fn direct(p: &CatalogApp) -> Result<(), String> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    let (url, hash) = match p.id {
        "XP8LGQXCHW003H" => ("https://down.kuwo.cn/mbox/kwmusicsetup.exe", "994632ec1524fde05474c4d7d98bb210d42403d5ebce42f25e18b14d5653be87"),
        "NetEase.CloudMusic" => ("https://d8.music.126.net/dmusic2/NeteaseCloudMusic_Music_official_3.1.46.205697_64.exe", "4f5d0fb6acd9ee94506aeebc3e9f4fcc4bffaf448360485a1eed949ec7fac986"),
        _ => return Err("本机软件源不可用，请从官网下载".into()),
    };
    let bytes = smooth_platform::web::fetch(url, 256 << 20, |_| {}).map_err(|_| "官网下载失败，请检查网络")?;
    if !checked_installer(&bytes, hash) {
        return Err("官方安装包已更新或校验失败，已停止安装".into());
    }
    let dir = std::env::temp_dir().join(format!("CareyDesk-{}-{}", std::process::id(), &hash[..12]));
    std::fs::create_dir(&dir).map_err(|_| "无法创建临时安装目录")?;
    let file = dir.join("installer.exe");
    let result = (|| -> std::io::Result<bool> {
        std::fs::File::create_new(&file)?.write_all(&bytes)?;
        let _lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file)?;
        if !checked_installer(&std::fs::read(&file)?, hash) {
            return Ok(false);
        }
        Ok(Command::new(&file).arg("/S").creation_flags(0x08000000).status()?.success())
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(dir);
    if matches!(result, Ok(true)) {
        Ok(())
    } else {
        Err("安装未完成，请检查权限或从官网下载".into())
    }
}
fn winget(p: &CatalogApp) -> Result<(), String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("未找到本机应用目录")?;
    let exe = PathBuf::from(root).join("Microsoft/WindowsApps/winget.exe");
    let Ok(status) = Command::new(exe).args(args(p)).creation_flags(0x08000000).status() else {
        return direct(p);
    };
    if status.code().is_some_and(|v| matches!(v as u32, 0x8a150039 | 0x8a150014 | 0x8a15000f)) && matches!(p.id, "XP8LGQXCHW003H" | "NetEase.CloudMusic") {
        return direct(p);
    }
    if status.success() {
        Ok(())
    } else {
        Err(format!("安装未完成（{:08X}）。如需验证，请打开官网手动完成", status.code().unwrap_or_default()))
    }
}
fn install(i: usize, run: impl FnOnce(&CatalogApp) -> Result<(), String>, mut probe: impl FnMut() -> Paths, mut status: impl FnMut(&str)) -> Result<Paths, String> {
    status("正在下载并静默安装，请稍候…");
    run(&APPS[i])?;
    status("安装已完成，正在查找应用…");
    for n in 0..5 {
        if n > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        let paths = probe();
        if paths[i].is_some() {
            return Ok(paths);
        }
    }
    Err("暂未检测到应用，请稍后重新打开列表".into())
}
impl App {
    pub fn select_catalog_app(&mut self, i: usize) {
        if let Some(path) = self.st.picker.paths[i].clone() {
            if APPS[i].category == Category::Cloud {
                let name = APPS[i].name;
                let hwnd = self.st.wins.iter().find(|w| [&w.exe, &w.aumid].into_iter().any(|v| dedicated::identify(v) == Some((Category::Cloud, name)))).map(|w| w.hwnd);
                self.close(false);
                if let Some(h) = hwnd {
                    smooth_platform::wins::activate(h);
                } else {
                    util::thread("cloud-launch", move || {
                        if name == "Google Drive" {
                            if let Some(root) = crate::sync::google_drive_root() {
                                if util::open(&root.to_string_lossy()) {
                                    return;
                                }
                            }
                        }
                        apps::launch(&path, false);
                    });
                }
                return;
            }
            self.set(|c| choose(c, path));
            self.save();
            self.dismiss_menu();
            self.dirty |= topic::VIEW | topic::MEDIA;
            self.say("默认播放器已更新", APPS[i].name);
        }
    }
    pub fn install_catalog_app(&mut self, i: usize, at: At, from: Option<Rect>) {
        if self.st.picker.busy.is_some() || self.st.picker.paths[i].is_some() {
            return;
        }
        self.st.picker.busy = Some(i);
        self.st.picker.failed = None;
        self.st.picker.status = "正在准备安装…".into();
        self.open_menu(What::Menu(Menu::InstallCatalogApp(i)), at.monitor, at.x, at.y);
        if let Some(p) = &mut self.shown.menu {
            p.from = from.unwrap_or(at.from);
        }
        let link = self.link.clone();
        util::thread("catalog-install", move || {
            let send = |e| link.send(Msg::Picker(e));
            let result = install(i, winget, || scan(&apps::installed()), |s| send(Event::Status(s.into())));
            send(Event::Done(i, result));
        });
    }
    pub fn picker_event(&mut self, e: Event) {
        match e {
            Event::Scan(paths) => self.st.picker.paths = paths,
            Event::Status(s) => self.st.picker.status = s,
            Event::Done(i, r) => {
                self.st.picker.busy = None;
                match r {
                    Ok(paths) => {
                        self.st.picker.paths = paths;
                        if self.shown.menu.as_ref().is_some_and(|p| p.what == What::Menu(Menu::InstallCatalogApp(i))) {
                            self.dismiss_menu();
                        }
                        let message = if APPS[i].category == Category::Music {
                            let path = self.st.picker.paths[i].clone().unwrap();
                            self.set(|c| choose(c, path));
                            self.save();
                            "已设为默认播放器"
                        } else {
                            "云盘列表已更新"
                        };
                        self.say(&format!("{} 已安装", APPS[i].name), message);
                        jobs::apps(&self.link);
                    }
                    Err(s) => {
                        self.st.picker.failed = Some(i);
                        self.say(&format!("{} 安装失败", APPS[i].name), &s);
                        self.st.picker.status = s;
                    }
                }
            }
        }
        self.dirty |= topic::VIEW | topic::APPS | topic::MEDIA;
    }
}

const ROW: f32 = 39.;
fn category(m: &Menu) -> Option<Category> {
    match m {
        Menu::Players => Some(Category::Music),
        Menu::Cloud => Some(Category::Cloud),
        _ => None,
    }
}
pub fn size(st: &State, m: &Menu) -> Option<(f32, f32)> {
    if matches!(m, Menu::InstallCatalogApp(_)) {
        return Some((334., 172.));
    }
    let kind = category(m)?;
    let extra = if entries(kind).any(|(i, _)| st.picker.paths[i].is_none()) { 25. } else { 0. };
    let browse = if kind == Category::Music { 34. } else { 0. };
    Some((288., 14. + 36. + ROW * entries(kind).count() as f32 + 25. + extra + browse))
}
fn logo(ui: &Ui, i: usize, r: Rect) {
    if let Some(bitmap) = ui.st.picker.paths[i].as_ref().and_then(|path| ui.st.icon(path)) {
        ui.p.image_fit(&bitmap, r, 1.);
        return;
    }
    let p = &APPS[i];
    let bg = rgb(p.color);
    let ink = if bg.luminance() > 0.46 { rgb(0x162131) } else { Color::WHITE };
    ui.p.fill_gradient(r, 8., &[(0., bg.mix(Color::WHITE, 0.12)), (1., bg)], false);
    let (x, y, k) = (r.cx(), r.cy(), r.w / 26.);
    if p.name == "Dropbox" {
        for (u, v) in [(-5., -6.), (5., -6.), (-5., 1.), (5., 1.), (0., 7.)] {
            for j in -3i32..=3 {
                let w = (4.6 - j.abs() as f32 * 1.35) * k;
                let h = y + (v + j as f32) * k;
                ui.p.line((x + u * k - w, h), (x + u * k + w, h), 1.1 * k, ink);
            }
        }
    } else if p.name == "Nextcloud" {
        ui.p.line((x - 8. * k, y), (x + 8. * k, y), 1.8 * k, ink);
        for (u, radius) in [(-8., 3.), (0., 5.), (8., 3.)] {
            ui.p.circle(x + u * k, y, radius * k, ink);
            ui.p.circle(x + u * k, y, (radius - 1.6) * k, bg);
        }
    } else if matches!(p.name, "iCloud" | "OneDrive") {
        let cloud = if p.name == "iCloud" { rgb(0x35a4ff) } else { Color::WHITE };
        for (u, v, radius) in [(-5., 2., 4.), (0., -1., 6.), (5., 2., 4.)] {
            ui.p.circle(x + u * k, y + v * k, radius * k, cloud);
        }
        ui.p.line((x - 5. * k, y + 4. * k), (x + 5. * k, y + 4. * k), 4. * k, cloud);
    } else if p.name == "Google Drive" {
        let a = (x, y - 8. * k);
        let b = (x - 8. * k, y + 6. * k);
        let c = (x + 8. * k, y + 6. * k);
        ui.p.line(a, b, 5. * k, rgb(0x0f9d58));
        ui.p.line(a, c, 5. * k, rgb(0xfbbc04));
        ui.p.line(b, c, 5. * k, rgb(0x4285f4));
    } else if p.name == "Spotify" {
        for j in 0..3 {
            let k = r.w / 26.;
            ui.p.arc(r.cx() - k, r.cy() + 14. * k, (19. - 4. * j as f32) * k, 2. * k, -0.064, 0.085, rgb(0x0a2418));
        }
    } else if p.name == "QQ音乐" {
        let (x, y, k) = (r.cx(), r.cy(), r.w / 26.);
        ui.p.circle(x, y, 9. * k, rgb(0xffdf55));
        ui.p.circle(x, y, 5.8 * k, bg);
        ui.p.line((x + 2. * k, y - 7. * k), (x + 2. * k, y + 2. * k), 2.1 * k, Color::WHITE);
        ui.p.line((x + 2. * k, y - 7. * k), (x + 6. * k, y - 5. * k), 2.1 * k, Color::WHITE);
        ui.p.circle(x, y + 2. * k, 2.7 * k, Color::WHITE);
    } else {
        ui.center(p.logo, r, if p.logo.chars().count() > 1 { 12. } else { 18. }, 700, ink);
    }
}
pub fn draw(ui: &mut Ui, m: &Menu) -> bool {
    let c = ui.c;
    let st = ui.st;
    let mut r = ui.p.area().inset(12., 7.);
    if let Menu::InstallCatalogApp(i) = *m {
        let p = &APPS[i];
        let mut head = r.cut_top(53.);
        logo(ui, i, head.cut_left(40.).center(32., 32.));
        ui.text(p.name, head.inset(6., 0.), 16., 650, c.text);
        let failed = st.picker.failed == Some(i);
        let busy = st.picker.busy.is_some();
        let mut foot = r.cut_bottom(46.).inset(3., 5.);
        if busy {
            ui.para(&format!("{}   {}", APPS[st.picker.busy.unwrap()].name, st.picker.status), r.inset(6., 5.), 13., c.dim);
            ui.button(foot, None, "后台继续", Kind::Normal, Act::None);
        } else {
            let question = format!("{} 尚未安装，是否需要自动下载并安装？", p.name);
            ui.para(if failed { &st.picker.status } else { &question }, r.inset(6., 3.), 14., c.text);
            let action = if failed { Act::Url(p.page.into()) } else { Act::InstallCatalogApp(i) };
            ui.button(foot.cut_left(174.), None, if failed { "打开官方下载页" } else { "是，自动安装" }, Kind::Primary, action);
            foot.cut_left(10.);
            ui.button(foot, None, "取消", Kind::Normal, Act::None);
        }
    } else if let Some(kind) = category(m) {
        let cloud = kind == Category::Cloud;
        ui.text(if cloud { "云端硬盘" } else { "默认音乐播放器" }, r.cut_top(36.).inset(6., 0.), 16., 650, c.text);
        let count = entries(kind).count();
        let found = entries(kind).filter(|(i, _)| st.picker.paths[*i].is_some()).count();
        let row_h = ((r.h - if cloud { 0. } else { 34. } - if found == count { 25. } else { 50. }) / count as f32).min(ROW);
        for installed in [true, false] {
            if !installed && found == count {
                continue;
            }
            ui.text(
                if !installed {
                    if cloud {
                        "更多云盘"
                    } else {
                        "更多播放器"
                    }
                } else if found == 0 {
                    if cloud {
                        "未发现已安装的云盘"
                    } else {
                        "未发现已安装的播放器"
                    }
                } else {
                    "本机已安装"
                },
                r.cut_top(25.).inset(6., 0.),
                12.,
                550,
                c.dim,
            );
            for (i, p) in entries(kind) {
                let path = st.picker.paths[i].as_deref();
                if installed != path.is_some() {
                    continue;
                }
                let row = r.cut_top(row_h).inset(0., 1.);
                let selected = !cloud && path == Some(default_player(st));
                if selected {
                    ui.p.fill(row, 10., c.accent.alpha(0.14));
                }
                let action = if installed { Act::SelectCatalogApp(i) } else { Act::Open(What::Menu(Menu::InstallCatalogApp(i))) };
                ui.spot(row, p.name, 10., action);
                let mut a = row.inset(7., 0.);
                let d = a.h.min(26.);
                logo(ui, i, a.cut_left(30.).center(d, d));
                a.cut_left(9.);
                if selected {
                    ui.p.icon(g::CHECK, a.cut_right(24.), 15., c.accent);
                }
                if !installed {
                    let tag = a.cut_right(58.).center(58., 22.);
                    ui.p.fill(tag, 11., c.text.alpha(0.07));
                    ui.center(
                        if st.picker.busy == Some(i) {
                            "安装中"
                        } else if st.picker.failed == Some(i) {
                            "安装失败"
                        } else {
                            "未安装"
                        },
                        tag,
                        11.,
                        500,
                        c.dim,
                    );
                }
                ui.text(p.name, a, 13.5, if selected { 650 } else { 500 }, if selected { c.accent } else { c.text });
            }
        }
        if !cloud {
            ui.button(r.cut_top(34.), None, "选择其他本机应用…", Kind::Quiet, Act::Browse(crate::pick::Purpose::Music));
        }
    } else {
        return false;
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_packages_use_exact_source_and_never_execute_in_tests() {
        for (i, p) in APPS.iter().enumerate() {
            let a = args(p);
            assert_eq!(&a[..5], &["install", "--id", p.id, "--exact", "--source"]);
            assert!(a.contains(&"--silent") && a.contains(&"--disable-interactivity"));
            assert!(p.page.starts_with("https://"));
            let mut states = vec![];
            let result = install(
                i,
                |app| {
                    assert_eq!(app.id, p.id);
                    Ok(())
                },
                || {
                    let mut paths = Paths::default();
                    paths[i] = Some("test".into());
                    paths
                },
                |s| states.push(s.to_owned()),
            )
            .unwrap();
            assert_eq!(states.len(), 2);
            assert_eq!(result[i].as_deref(), Some("test"));
            assert!(install(i, |_| Err("offline".into()), || panic!("failed install must not select"), |_| {}).is_err());
        }
    }
    #[test]
    fn video_players_are_pinnable_and_absent_from_music_discovery() {
        let mut st = crate::render::demo(false, None, None);
        for (i, p) in APPS.iter().enumerate() {
            assert_eq!(dedicated::identify(p.name), Some((p.category, p.name)));
            assert_eq!(dedicated::identify(p.id), Some((p.category, p.name)));
            for exe in p.exes.split('|') {
                assert_eq!(identify(exe), Some(i), "{exe}");
            }
        }
        for id in
            ["PotPlayer", "PotPlayerMini64.exe", "PotPlayerMini.exe", "vlc.exe", "mpv.exe", "KMPlayer.exe", "剪映", "Bilibili", "腾讯视频", "爱奇艺", "抖音", "Premiere", "Steam", "Edge", "微信", "T3"]
        {
            assert_eq!(identify(id), None);
            assert!(!crate::drawer::dock_locked(&st, id));
            st.cfg.bar.pins = Some(vec![]);
            assert!(matches!(crate::search::with_app(&st, id)[1][0].2, Act::Pin(_)));
            st.cfg.bar.pins = Some(vec![id.into()]);
            assert!(matches!(crate::search::with_app(&st, id)[1][0].2, Act::Unpin(_)));
        }
    }

    #[test]
    fn cloud_scan_is_separate_from_music_and_requires_a_real_target() {
        let mut st = crate::render::demo(false, None, None);
        let dir = std::env::temp_dir().join(format!("careydesk-cloud-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["Life115.exe", "BaiduNetdisk.exe", "GoogleDriveFS.exe", "PotPlayerMini64.exe", "Quark.exe", "Nextcloud.exe"];
        let list: Vec<_> = files
            .iter()
            .map(|exe| {
                let file = dir.join(exe);
                if *exe != "Nextcloud.exe" {
                    std::fs::write(&file, []).unwrap();
                }
                apps::App { target: file.to_string_lossy().into(), ..Default::default() }
            })
            .collect();
        st.picker.paths = from_apps(&list);
        let installed: Vec<_> = entries(Category::Cloud).filter(|(i, _)| st.picker.paths[*i].is_some()).map(|(_, p)| p.name).collect();
        assert_eq!(installed, ["115生活", "百度网盘", "Google Drive"]);
        assert_eq!(st.picker.music_paths().count(), 0);
        st.cfg.music.player.clear();
        st.cfg.general.music_player.clear();
        assert_eq!(default_player(&st), "");
        assert_eq!(size(&st, &Menu::Cloud), Some((288., 607.)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn catalog_sections_have_natural_heights() {
        let mut st = crate::render::demo(false, None, None);
        let menu = Menu::Players;
        let empty = size(&st, &menu).unwrap();
        st.picker.paths[0] = Some("cloudmusic.exe".into());
        assert_eq!(size(&st, &menu).unwrap(), empty);
        st.picker.paths.fill(Some("local.exe".into()));
        assert_eq!(size(&st, &menu).unwrap().1, empty.1 - 25.);
        assert_eq!(size(&st, &Menu::InstallCatalogApp(1)), Some((334., 172.)));
    }
    #[test]
    fn only_exact_player_names_and_persistent_local_choice() {
        assert_eq!(identify(r"C:\Apps\QQMusic.EXE"), Some(2));
        assert_eq!(identify("notQQMusic.exe"), None);
        assert!(!checked_installer(b"HTML", &util::sha256(b"HTML")));
        assert!(!checked_installer(b"MZbad", &util::sha256(b"MZgood")));
        assert!(checked_installer(b"MZgood", &util::sha256(b"MZgood")));
        let mut c = Config::default();
        choose(&mut c, "player.exe".into());
        let copy: Config = serde_json::from_value(serde_json::to_value(c).unwrap()).unwrap();
        assert_eq!(copy.music.player, "player.exe");
        assert_eq!(copy.general.music_player, copy.music.player);
    }
}
