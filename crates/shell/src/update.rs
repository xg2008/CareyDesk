//! Updating. The new version is fetched, checked and tried before anything is replaced. The old file
//! stays next to it, and that old program watches over the first seconds of the new one: if it does not
//! start, everything goes back to how it was.
use crate::jobs::{Link, Msg};
use crate::{guard, win};
use smooth_core::i18n::tr;
use smooth_core::release::{self, Memory, Release, LARGEST, REPO};
use smooth_core::store;
use smooth_platform::util::{sha256, thread};
use smooth_platform::{tools, web};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};

/// What came of looking for a new version.
pub enum Answer {
    Newest(Release),
    /// There is no release, or none this program could use.
    Nothing,
    Silence,
}

/// What is remembered between two runs.
pub fn memory_file() -> PathBuf {
    crate::app::file("update.json")
}
fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// The files next to the program that updating needs: the one to come and the one before.
fn new(exe: &Path) -> PathBuf {
    exe.with_extension("new.exe")
}
fn old(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}
/// Once nobody needs them any more.
pub fn clean() {
    for f in [new(&exe()), old(&exe())] {
        let _ = std::fs::remove_file(f);
    }
}

/// GitHub shows a private repository only to those who have signed in, and `gh` has, if it is there.
/// Smooth itself never sees a password or a token.
fn gh(args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("gh").arg("api").args(args).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn latest() -> windows::core::Result<Option<String>> {
    let path = format!("repos/{REPO}/releases/latest");
    match web::get(&format!("https://api.github.com/{path}")) {
        Err(e) if web::missing(&e) => Ok(gh(&[&path]).map(|b| String::from_utf8_lossy(&b).into_owned())),
        r => r.map(Some),
    }
}

pub(crate) fn should_sync_wallpapers(release_version: release::Version, own: release::Version, has_active_pack: bool, wallpaper_enabled: bool) -> bool {
    release_version == own && (has_active_pack || wallpaper_enabled)
}

pub fn look(link: &Link, wallpaper_enabled: bool) {
    let link = link.clone();
    thread("update", move || {
        let text = latest();
        let answer = match &text {
            Ok(t) => t.as_deref().and_then(release::read).map_or(Answer::Nothing, Answer::Newest),
            Err(_) => Answer::Silence,
        };
        // Only follow the running release so a failed executable update never
        // publishes the next release's wallpapers. Existing wallpaper users
        // upgrading from pre-pack builds automatically acquire the verified pack.
        let has_pack = crate::wallpack::active(&crate::app::file("wallpapers")).is_some();
        let sync = matches!(&answer, Answer::Newest(r) if should_sync_wallpapers(r.version, release::Version::own(), has_pack, wallpaper_enabled));
        link.send(Msg::Release(answer));
        if sync {
            if let Ok(Some(json)) = text {
                // Let the previous version finish its 20-second startup watchdog.
                if old(&exe()).exists() {
                    std::thread::sleep(Duration::from_secs(21));
                }
                sync_pack(&link, &json, false);
            }
        }
    });
}

/// Silently backfill the multi-ratio wallpaper pack right after an in-app
/// upgrade when wallpapers are enabled and no verified pack is active yet,
/// even if background update checks are switched off.
pub fn sync_wallpapers_after_update(link: &Link, wallpaper_enabled: bool) {
    if !wallpaper_enabled || crate::wallpack::active(&crate::app::file("wallpapers")).is_some() {
        return;
    }
    let link = link.clone();
    thread("wallpapers-upgrade", move || {
        if old(&exe()).exists() {
            std::thread::sleep(Duration::from_secs(21));
        }
        let Ok(Some(json)) = latest() else { return };
        let Some(r) = release::read(&json) else { return };
        let has_pack = crate::wallpack::active(&crate::app::file("wallpapers")).is_some();
        if should_sync_wallpapers(r.version, release::Version::own(), has_pack, wallpaper_enabled) {
            sync_pack(&link, &json, false);
        }
    });
}

pub fn download_wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || {
        if let Ok(Some(json)) = latest() {
            sync_pack(&link, &json, true);
        } else {
            link.send(Msg::PackReady(false));
        }
    });
}

fn sync_pack(link: &Link, json: &str, manual: bool) {
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_guard) = BUSY.try_lock() else { return };
    let sync = || {
        release::read(json)?;
        let (pack, sums) = release::wallpaper_assets(json)?;
        let root = crate::app::file("wallpapers");
        if !manual && crate::wallpack::active(&root) == Some(root.join(format!("pack-{}", pack.sum))) {
            return Some(());
        }
        let fetch = |a: &release::Asset| download(&a.url, &a.api, a.size, &a.sum, |_| {}).ok();
        if !crate::wallpack::listed(&fetch(&sums)?, &pack.sum) {
            return None;
        }
        crate::wallpack::install(&root, &fetch(&pack)?, &pack.sum).ok()
    };
    link.send(Msg::PackReady(sync().is_some()));
}

/// Fetch it and put it in place. When that has worked, this program only has to end.
pub fn fetch(link: &Link, r: Release, trial: bool) {
    let link = link.clone();
    thread("update", move || {
        let mut r = r;
        if r.tools.is_some() && !crate::install::tools_enabled() {
            r.tools = None;
        }
        let total = r.size + r.tools.as_ref().map_or(0, |t| t.size);
        let done = bytes(&link, &r.url, &r.api, r.size, &r.sum, 0, total).and_then(|b| {
            let tools = r.tools.as_ref().map(|t| bytes(&link, &t.url, &t.api, t.size, &t.sum, r.size, total)).transpose()?;
            replace(&exe(), &b, &r, trial, tools.as_deref())
        });
        link.send(Msg::Updated(done));
    });
}
fn bytes(link: &Link, url: &str, api: &str, size: u64, sum: &str, offset: u64, total: u64) -> Result<Vec<u8>, String> {
    let mut told = offset * 100 / total.max(1);
    let part = |n: usize| {
        let p = ((offset + n as u64) * 100 / total.max(1)).min(100);
        if p >= told + 2 {
            told = p;
            link.send(Msg::Fetched(p as f32 / 100.0));
        }
    };
    if size > LARGEST {
        return Err(tr("What arrived is not what was published").into());
    }
    download(url, api, size, sum, part)
}

fn download(url: &str, api: &str, size: u64, sum: &str, part: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let b = match web::fetch(url, size as usize, part) {
        Err(e) if web::missing(&e) => {
            let path = api.strip_prefix("https://api.github.com/").unwrap_or(api);
            gh(&["-H", "Accept: application/octet-stream", path]).ok_or(e.message())?
        }
        b => b.map_err(|e| e.message())?,
    };
    verify(&b, size, sum)?;
    Ok(b)
}

fn verify(b: &[u8], size: u64, sum: &str) -> Result<(), String> {
    if b.len() as u64 != size || sum.len() != 64 || sha256(b) != sum {
        return Err(tr("What arrived is not what was published").into());
    }
    Ok(())
}

// Extract flat files only, optionally wrapped in tools/. Never interpret a zip
// entry as a destination path or a link. Reject duplicate names and oversized bundles.
const EXTRACT: &str = include_str!("../../../scripts/extract_tools.ps1");

fn stage_tools(dir: &Path, bytes: &[u8]) -> bool {
    let stage = dir.join("tools.new");
    if fs::create_dir(&stage).is_err() {
        return false;
    }
    let zip = stage.join("bundle.zip");
    let extract = || -> std::io::Result<bool> {
        fs::write(&zip, bytes)?;
        let root = std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?;
        let status = Command::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", EXTRACT])
            .env("CAREY_ZIP", &zip)
            .env("CAREY_STAGE", &stage)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .status()?;
        fs::remove_file(zip)?;
        let complete = tools::COMPANIONS.iter().chain(tools::NOTICES).all(|name| stage.join(name).is_file());
        Ok(status.success() && complete && fs::read_dir(&stage)?.count() == tools::COMPANIONS.len() + tools::NOTICES.len())
    };
    if extract().unwrap_or(false) {
        return true;
    }
    let _ = fs::remove_dir_all(stage);
    false
}

// The old executable owns this transaction until the new shell passes its watchdog.
struct ToolSwap {
    live: PathBuf,
    previous: Option<PathBuf>,
}
impl ToolSwap {
    fn owned_folder(dir: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if !dir.symlink_metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0) {
            return false;
        }
        let Ok(mut entries) = fs::read_dir(dir) else { return false };
        entries.all(|entry| {
            let Ok(entry) = entry else { return false };
            entry.file_type().is_ok_and(|t| t.is_file())
                && (crate::arroxy::PORTABLES.iter().any(|f| entry.file_name() == *f) || tools::COMPANIONS.iter().chain(tools::NOTICES).any(|name| entry.file_name() == *name))
        })
    }

    fn activate(dir: &Path) -> Option<Self> {
        let live = dir.join("tools");
        let stage = dir.join("tools.new");
        let old = dir.join("tools.old");
        // A portable executable can be next to somebody else's tools directory.
        // Only switch folders we can identify as companion installations.
        if live.exists() && !Self::owned_folder(&live) {
            let _ = fs::remove_dir_all(stage);
            return None;
        }
        for name in crate::arroxy::PORTABLES {
            let portable = live.join(name);
            if portable.is_file() && fs::copy(&portable, stage.join(name)).is_err() {
                let _ = fs::remove_dir_all(stage);
                return None;
            }
        }
        let previous = live.exists().then_some(old);
        if let Some(old) = &previous {
            if fs::rename(&live, old).is_err() {
                let _ = fs::remove_dir_all(stage);
                return None;
            }
        }
        if fs::rename(&stage, &live).is_err() {
            if let Some(old) = previous {
                let _ = fs::rename(old, live);
            }
            let _ = fs::remove_dir_all(stage);
            return None;
        }
        Some(Self { live, previous })
    }
    fn finish(self, keep: bool) {
        if keep {
            if let Some(old) = self.previous {
                let _ = fs::remove_dir_all(old);
            }
        } else {
            let failed = self.live.with_file_name("tools.new");
            if fs::rename(&self.live, &failed).is_ok() {
                if let Some(old) = self.previous {
                    let _ = fs::rename(old, self.live);
                }
                let _ = fs::remove_dir_all(failed);
            }
        }
    }
}

fn version_matches(output: &str, expected: release::Version) -> bool {
    let Some((app, tag)) = output.split_once(' ') else { return false };
    app == smooth_core::APP && (release::Version::parse(tag) == Some(expected) || tag == format!("{}.{}{}", expected.0, expected.1, expected.2))
}

fn replace(exe: &Path, bytes: &[u8], r: &Release, trial: bool, tools: Option<&[u8]>) -> Result<(), String> {
    let (new, old) = (new(exe), old(exe));
    let write = || {
        use std::io::Write;
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    // A folder that belongs to administrators, for example.
    write().map_err(|e| format!("{} {e}", tr("Smooth cannot change its own file:")))?;
    if !says(&new).is_some_and(|s| version_matches(&s, r.version)) {
        let _ = std::fs::remove_file(&new);
        return Err(tr("The new version does not start on this computer").into());
    }
    let staged = tools.is_some_and(|b| exe.parent().is_some_and(|dir| stage_tools(dir, b)));
    if tools.is_some() && !staged {
        let _ = fs::remove_file(&new);
        return Err(tr("What arrived is not what was published").into());
    }
    make_room(&old, Duration::from_secs(30));
    // Windows lets a program that is running be renamed, but not overwritten.
    let swapped = std::fs::rename(exe, &old).and_then(|_| std::fs::rename(&new, exe).inspect_err(|_| drop(std::fs::rename(&old, exe))));
    if let Err(e) = swapped {
        if staged {
            let _ = fs::remove_dir_all(exe.with_file_name("tools.new"));
        }
        let _ = fs::remove_file(&new);
        return Err(format!("{} {e}", tr("Smooth cannot change its own file:")));
    }
    let mut c = Command::new(&old);
    c.args(["--handover", &std::process::id().to_string(), &r.version.to_string()]).args(staged.then_some("--tools-ready")).args(trial.then_some("--try"));
    c.creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn().map(drop).map_err(|e| {
        if staged {
            let _ = fs::remove_dir_all(exe.with_file_name("tools.new"));
        }
        let _ = std::fs::rename(exe, &new);
        let _ = std::fs::rename(&old, exe);
        e.to_string()
    })
}
/// Right after an update the program before it still watches over this one, and Windows keeps the file of whatever is running.
fn make_room(old: &Path, time: Duration) {
    let since = Instant::now();
    while std::fs::remove_file(old).is_err() && old.exists() && since.elapsed() < time {
        std::thread::sleep(Duration::from_millis(200));
    }
}
/// What a program answers to `--version`, if it does so within a moment.
fn says(exe: &Path) -> Option<String> {
    let mut p = Command::new(exe).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    // Whoever looks for viruses wants to see a new program first, and may take a while.
    let end = wait(&mut p, Duration::from_secs(20));
    if end.is_none() {
        let _ = p.kill();
    }
    let out = p.wait_with_output().ok()?;
    end.filter(|ok| *ok).map(|_| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
/// `Some(true)`: it has ended well. `None`: it is still running after that time.
fn wait(p: &mut Child, time: Duration) -> Option<bool> {
    let since = Instant::now();
    loop {
        if let Ok(Some(s)) = p.try_wait() {
            return Some(s.success());
        }
        if since.elapsed() > time {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The old program, started under its new name: wait for the running copy to end, start the new one,
/// and take its place again if it ends badly or never gets anywhere.
pub fn hand_over(pid: u32, version: &str, args: &[String]) {
    let me = exe();
    // smooth.old.exe → smooth.exe
    let exe = me.with_extension("").with_extension("exe");
    if old(&exe) != me {
        return;
    }
    // Never terminate an arbitrary PID. A timeout rolls the transaction back.
    let ended = guard::ended(pid, Duration::from_secs(20));
    let staged = args.first().is_some_and(|flag| flag == "--tools-ready");
    let swap = if staged && ended {
        let dir = exe.parent().unwrap();
        smooth_platform::tools::stop_companion_tools(dir);
        ToolSwap::activate(dir)
    } else {
        None
    };
    let args = &args[usize::from(staged)..];
    let start = || Command::new(&exe).args(args).args(args.is_empty().then_some("--background")).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    if staged && !ended {
        let _ = fs::remove_dir_all(exe.with_file_name("tools.new"));
    }
    let ok = ended
        && (!staged || swap.is_some())
        && start().is_ok_and(|mut p| match wait(&mut p, Duration::from_secs(20)) {
            // Somebody may have closed it already.
            Some(ok) => ok,
            None if win::there() => true,
            None => {
                let _ = p.kill();
                false
            }
        });
    if let Some(swap) = swap {
        swap.finish(ok);
    }
    if ok {
        return;
    }
    // Its guard may still be busy with the taskbar, so the file can be renamed but not deleted.
    let _ = std::fs::remove_file(new(&exe));
    if std::fs::rename(&exe, new(&exe)).and_then(|_| std::fs::rename(&me, &exe)).is_ok() {
        let mut m: Memory = store::load(&memory_file());
        m.failed = version.into();
        let _ = store::save(&memory_file(), &m);
    }
    let _ = start();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wallpaper_sync_policy_backfills_enabled_upgrades_and_skips_opt_out() {
        let own = release::Version(2, 4, 1);
        let newer = release::Version(2, 4, 2);
        // Existing wallpaper users upgrading without an active pack acquire the multi-ratio pack.
        assert!(should_sync_wallpapers(own, own, false, true));
        // Users who already installed a pack keep following the running release.
        assert!(should_sync_wallpapers(own, own, true, false));
        assert!(should_sync_wallpapers(own, own, true, true));
        // Users with wallpapers off and no active pack never get an unasked download.
        assert!(!should_sync_wallpapers(own, own, false, false));
        // Never publish a newer release's wallpaper pack before upgrading the executable.
        assert!(!should_sync_wallpapers(newer, own, true, true));
        assert!(!should_sync_wallpapers(newer, own, false, true));
    }

    #[test]
    fn validates_both_tag_styles_and_asset_bytes() {
        let target = release::Version::parse("v2.2.0").unwrap();
        assert!(target > release::Version::parse("2.1.1").unwrap());
        assert!(version_matches("CareyDesk 2.2.0", target));
        for tag in ["v2.00", "v2.0.0"] {
            assert!(version_matches("CareyDesk 2.0.0", release::Version::parse(tag).unwrap()));
        }
        for tag in ["v2.11", "v2.1.1"] {
            let patch = release::Version::parse(tag).unwrap();
            assert!(version_matches("CareyDesk 2.1.1", patch));
            assert!(!version_matches("CareyDesk 2.1.0", patch));
        }
        let v = release::Version(2, 1, 0);
        for tag in ["v2.10", "v2.1.0"] {
            assert!(version_matches("CareyDesk 2.1.0", release::Version::parse(tag).unwrap()));
        }
        assert!(version_matches("CareyDesk 2.1", v));
        assert!(version_matches("CareyDesk 2.1.0", v));
        assert!(version_matches("CareyDesk 1.01", release::Version(1, 0, 1)));
        assert!(!version_matches("CareyDesk 2.1-beta", v));
        assert!(!version_matches("Other 2.1", v));
        let sum = sha256(b"abc");
        assert!(verify(b"abc", 3, &sum).is_ok());
        assert!(verify(b"abd", 3, &sum).is_err());
        assert!(verify(b"abc", 2, &sum).is_err());
    }

    #[test]
    fn zip_staging_and_watchdog_rollback() {
        let dir = std::env::temp_dir().join(format!("CareyDesk tools {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let live = dir.join("tools");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("CareyFiles.exe"), b"original").unwrap();
        assert!(!stage_tools(&dir, b"broken zip"));
        assert!(!dir.join("tools.new").exists());
        let pack = |names: &[&str]| {
            assert!(Command::new("tar.exe").current_dir(&dir).args(["-acf", "bundle.zip"]).args(names).status().unwrap().success());
        };
        let all = [tools::COMPANIONS, tools::NOTICES].concat();
        for name in &all {
            fs::write(dir.join(name), b"new").unwrap();
        }
        pack(tools::COMPANIONS);
        assert!(!stage_tools(&dir, &fs::read(dir.join("bundle.zip")).unwrap()));
        pack(&all);
        let zip = fs::read(dir.join("bundle.zip")).unwrap();
        let mut traversal = zip.clone();
        for i in 0..traversal.len() - 14 {
            if traversal[i..].starts_with(b"CareyPhoto.exe") {
                traversal[i..i + 14].copy_from_slice(b"../outside.exe");
            }
        }
        assert!(!stage_tools(&dir, &traversal));
        assert!(!dir.join("outside.exe").exists() && !dir.join("tools.new").exists());
        fs::write(live.join("unrelated"), b"keep").unwrap();
        assert!(stage_tools(&dir, &zip));
        assert!(ToolSwap::activate(&dir).is_none());
        assert_eq!(fs::read(live.join("unrelated")).unwrap(), b"keep");
        fs::remove_file(live.join("unrelated")).unwrap();
        for name in crate::arroxy::PORTABLES {
            fs::write(live.join(name), b"external").unwrap();
        }
        for keep in [false, true] {
            assert!(stage_tools(&dir, &zip));
            let swap = ToolSwap::activate(&dir).unwrap();
            assert_eq!(fs::read(live.join("CareyPhoto.exe")).unwrap(), b"new");
            swap.finish(keep);
            for name in crate::arroxy::PORTABLES {
                assert_eq!(fs::read(live.join(name)).unwrap(), b"external");
            }
            let expected: &[u8] = if keep { b"new" } else { b"original" };
            assert_eq!(fs::read(live.join("CareyFiles.exe")).unwrap(), expected);
            assert_eq!(live.join("CareyPhoto.exe").exists(), keep);
            assert!(!dir.join("tools.old").exists() && !dir.join("tools.new").exists());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_of_the_files() {
        let exe = Path::new(r"C:\Some.folder\smooth.exe");
        assert_eq!(new(exe), Path::new(r"C:\Some.folder\smooth.new.exe"));
        assert_eq!(old(exe).with_extension("").with_extension("exe"), exe);
    }
    /// Two updates in a row: the second one waits for the watch of the first to end.
    #[test]
    fn waits_for_a_file_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let old = std::env::temp_dir().join(format!("smooth-room-{}.exe", std::process::id()));
        std::fs::write(&old, "the one before").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
        make_room(&old, Duration::from_millis(100));
        assert!(old.exists());
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        make_room(&old, Duration::from_secs(20));
        assert!(!old.exists());
        t.join().unwrap();
    }
    /// Something that is not the program must leave the running one alone.
    #[test]
    fn a_wrong_file_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("smooth-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("smooth.exe");
        std::fs::write(&exe, "the old one").unwrap();
        let r = Release { tools: None, version: release::Version(9, 9, 9), notes: vec![], url: String::new(), api: String::new(), size: 0, sum: String::new(), page: String::new() };
        assert!(replace(&exe, b"not a program", &r, false, None).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
