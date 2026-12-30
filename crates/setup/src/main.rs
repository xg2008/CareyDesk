#![windows_subsystem = "windows"]
mod dialog;
mod payload;

use payload::Result;
use smooth_core::{APP, DISPLAY_VERSION};
use smooth_platform::{apps, util};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::{w, GUID, HSTRING},
    Win32::{
        Foundation::*,
        System::{Com::*, Registry::HKEY_CURRENT_USER as USER, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CareyDesk";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const EXE: &str = "CareyDesk.exe";

#[derive(Debug, PartialEq)]
enum Mode {
    Interactive,
    Silent,
    Verify,
    Invalid,
}

fn mode(args: &[String]) -> Mode {
    match args {
        [] => Mode::Interactive,
        [s] if s.eq_ignore_ascii_case("/silent") || s.eq_ignore_ascii_case("--silent") => Mode::Silent,
        [s] if s == "--verify-payload" => Mode::Verify,
        _ => Mode::Invalid,
    }
}

fn main() {
    let how = mode(&std::env::args().skip(1).collect::<Vec<_>>());
    let result = match how {
        Mode::Invalid => std::process::exit(2),
        Mode::Verify => payload::verify(),
        _ => run(how == Mode::Silent),
    };
    if let Err(e) = result {
        if how == Mode::Interactive {
            unsafe {
                carey_native::message(std::ptr::null_mut(), HSTRING::from(e.to_string()).as_ptr(), w!("CareyDesk").0, MB_OK.0);
            }
        }
        std::process::exit(1);
    }
}

fn run(silent: bool) -> Result<()> {
    if payload::ZIP.is_empty() {
        return Err("请运行完整安装包".into());
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        // Held until process exit, including while the options dialog is open.
        let gate = CreateMutexW(None, false, w!(r"Local\CareyDesk.Setup"))?;
        match WaitForSingleObject(gate, 0) {
            WAIT_OBJECT_0 | WAIT_ABANDONED => (),
            WAIT_TIMEOUT => std::process::exit(3),
            _ => return Err(windows::core::Error::from_thread().into()),
        }
    }
    let mut setup = Setup::load()?;
    let action = if silent { dialog::INSTALL } else { dialog::choose(&mut setup)? };
    if action == 0 {
        return Ok(());
    }
    setup.validate()?;
    if action == dialog::REMOVE_APP {
        setup.uninstall()?;
    } else {
        setup.install()?;
    }
    if !silent {
        let msg = if action == dialog::REMOVE_APP { w!("已卸载并还原。") } else { w!("安装完成。") };
        unsafe {
            carey_native::message(std::ptr::null_mut(), msg.0, w!("CareyDesk").0, MB_OK.0);
        }
    }
    Ok(())
}

fn folder(id: &GUID) -> Result<PathBuf> {
    let p = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)? };
    Ok(PathBuf::from(util::take(p)))
}

struct Setup {
    target: PathBuf,
    existing: bool,
    desktop_link: PathBuf,
    tools: bool,
    desktop: bool,
    autostart: bool,
    launch: bool,
    clean: bool,
}

impl Setup {
    fn load() -> Result<Self> {
        let registered = util::reg_text(USER, REMOVE, "InstallLocation").filter(|s| !s.trim().is_empty());
        let target = registered.as_ref().map(PathBuf::from).unwrap_or(folder(&FOLDERID_LocalAppData)?.join("Programs").join(APP));
        let existing = target.join(EXE).is_file() || registered.is_some() && is_app_dir(&target);
        let desktop_link = folder(&FOLDERID_Desktop)?.join("CareyDesk.lnk");
        Ok(Self {
            target,
            existing,
            tools: util::reg_text(USER, REMOVE, "InstallTools").as_deref() != Some("0"),
            desktop: !existing || desktop_link.is_file(),
            desktop_link,
            autostart: !existing || util::reg_text(USER, RUN, APP).is_some(),
            launch: true,
            clean: false,
        })
    }

    fn validate(&self) -> Result<()> {
        let dir = &self.target;
        if !dir.is_absolute() || dir.file_name().is_none() || dir.components().any(|p| p == std::path::Component::ParentDir) {
            return Err("请选择专用安装目录".into());
        }
        payload::check_path(dir)?;
        payload::check_path(&dir.join("tools"))?;
        let exe = dir.join(EXE);
        payload::check_path(&exe)?;
        if !self.existing && (!is_app_dir(dir) || dir.exists() && dir.read_dir()?.next().is_some()) {
            return Err("首次安装请选择空的 CareyDesk 文件夹".into());
        }
        if exe.exists() && !smooth_platform::wins::describe(&exe.to_string_lossy()).starts_with("CareyDesk ") {
            return Err("无法确认已安装的 CareyDesk 程序".into());
        }
        Ok(())
    }

    fn deploy(&self, main_only: bool) -> Result<()> {
        let exe = self.target.join(EXE);
        payload::deploy(payload::ZIP, &self.target, self.tools, main_only, |helper| {
            if exe.exists() {
                run_helper(Command::new(helper).arg("--prepare-upgrade").arg(&self.target))?;
                wait_until(|| fs::OpenOptions::new().write(true).open(&exe).is_ok())?;
            }
            Ok(())
        })
    }

    fn uninstall(&self) -> Result<()> {
        if !self.existing {
            return Err("未检测到已安装的 CareyDesk".into());
        }
        let exe = self.target.join(EXE);
        // Version 1 does not implement the path-checked uninstall switches.
        if !exe.is_file() || util::reg_text(USER, REMOVE, "DisplayVersion").is_some_and(|v| v.starts_with("1.")) {
            self.deploy(true)?;
        }
        run_helper(Command::new(&exe).arg(if self.clean { "--uninstall-clean" } else { "--uninstall-now" }))?;
        wait_until(|| !exe.exists())
    }

    fn install(&self) -> Result<()> {
        self.deploy(false)?;
        let exe = self.target.join(EXE);
        let path = exe.to_string_lossy();
        let menu = folder(&FOLDERID_Programs)?.join(APP);
        fs::create_dir_all(&menu)?;
        for (label, args) in [(APP, ""), ("恢复 Windows 原生任务栏", "--restore"), ("卸载 CareyDesk", "--uninstall")] {
            apps::write_link(&menu.join(format!("{label}.lnk")), &path, args, label)?;
        }
        if self.desktop {
            apps::write_link(&self.desktop_link, &path, "", APP)?;
        } else if self.existing && self.desktop_link.is_file() {
            fs::remove_file(&self.desktop_link)?;
        }
        if self.autostart {
            util::reg_set_text(USER, RUN, APP, &format!("\"{path}\""))?;
        } else {
            util::reg_delete(USER, RUN, APP);
        }
        for (key, value) in [
            ("DisplayName", APP),
            ("DisplayVersion", DISPLAY_VERSION),
            ("Publisher", "CareyDesk contributors"),
            ("InstallLocation", &self.target.to_string_lossy()),
            ("InstallTools", if self.tools { "1" } else { "0" }),
            ("DisplayIcon", &path),
            ("UninstallString", &format!("\"{path}\" --uninstall")),
        ] {
            util::reg_set_text(USER, REMOVE, key, value)?;
        }
        for key in ["NoModify", "NoRepair"] {
            util::reg_set_u32(USER, REMOVE, key, 1)?;
        }
        run_helper(Command::new(&exe).arg("--sync-photo"))?;
        // Optional offline sidecar. Only accept bytes pinned by this setup build.
        if let (Some(sum), Ok(setup)) = (option_env!("CAREY_WALL_SHA"), std::env::current_exe()) {
            let archive = setup.with_file_name(smooth_core::release::WALLPAPERS);
            if archive.is_file() {
                run_helper(Command::new(&exe).arg("--install-wallpapers").arg(archive).arg(sum))?;
            }
        }
        if self.launch {
            Command::new(exe).arg("--background").current_dir(&self.target).spawn()?;
        }
        Ok(())
    }
}

fn is_app_dir(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP))
}

fn wait_until(mut done: impl FnMut() -> bool) -> Result<()> {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(60) {
            return Err("程序仍在使用，请退出后重试".into());
        }
        sleep(Duration::from_millis(150));
    }
    Ok(())
}

fn run_helper(command: &mut Command) -> Result<()> {
    let mut child = command.current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    wait_until(|| child.try_wait().is_ok_and(|s| s.is_some()))?;
    if !child.wait()?.success() {
        return Err("操作失败，请检查安装路径并退出正在运行的程序后重试".into());
    }
    Ok(())
}

#[test]
fn silent_is_explicit_and_verification_never_installs() {
    assert_eq!(mode(&[]), Mode::Interactive);
    for s in ["/silent", "--silent", "/SILENT"] {
        assert_eq!(mode(&[s.into()]), Mode::Silent);
    }
    assert_eq!(mode(&["--verify-payload".into()]), Mode::Verify);
    assert_eq!(mode(&["--silent".into(), "--uninstall".into()]), Mode::Invalid);
    assert_eq!(mode(&["--other".into()]), Mode::Invalid);
}
