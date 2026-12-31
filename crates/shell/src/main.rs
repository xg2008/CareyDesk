#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod app_picker;
mod arrange;
mod arroxy;
mod backdrop;
mod badges;
mod careydesk;
mod clips;
mod convert;
mod cursor_trail;
mod cursors;
mod desktop;
mod desktop_widgets;
mod dock;
mod drawer;
mod drop;
mod energy;
mod exit_app;
mod fence_organize;
mod fences;
mod gaze;
mod guard;
mod icons;
mod input;
mod install;
mod jelly;
mod jobs;
mod layout;
mod migration;
mod overlay;
mod pick;
mod pin_heal;
mod profile;
mod project;
mod render;
mod search;
mod state;
mod surface;
mod sync;
mod tactile3d;
mod take;
mod ui;
mod ui_bridge;
mod uia;
mod update;
mod views;
mod wallpack;
mod win;

use smooth_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "CareyDesk [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   confirm removal of that copy
  --uninstall-now   remove and keep personal data
  --uninstall-clean remove including personal data
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_polish(util::system_look().polish);
    match first {
        "" | "--try" | "--background" => run(first == "--try", first == "--background"),
        "--prepare-upgrade" | "--sync-photo" => {
            let result = if first == "--prepare-upgrade" { install::prepare_upgrade(std::path::Path::new(arg(1))) } else { install::sync_photo() };
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--convert-image" => {
            use smooth_core::converter::{convert_file, ConvertTarget};
            let Some(target) = ConvertTarget::ALL.into_iter().find(|t| t.extension().eq_ignore_ascii_case(arg(1))) else { std::process::exit(2) };
            if convert_file(std::path::Path::new(arg(2)), target, None).is_err() {
                std::process::exit(1);
            }
        }
        "--disk" | "--clean" => {
            if !smooth_platform::tools::disk_action(std::path::Path::new(arg(1)), first == "--clean") {
                std::process::exit(1);
            }
        }
        "--fences-toggle" | "--fences-new" => {
            let call = if first == "--fences-new" { win::Call::NewFence } else { win::Call::ToggleFences };
            let Ok(exe) = std::env::current_exe() else { return };
            if win::call_for(call, Some(&exe)).is_none() {
                if std::process::Command::new(&exe).arg("--background").spawn().is_err() {
                    return;
                }
                let since = Instant::now();
                while since.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(100));
                    if win::call_for(call, Some(&exe)).is_some() {
                        break;
                    }
                }
            }
        }
        "--restart-after" => {
            if let Ok(pid) = arg(1).parse() {
                if guard::ended(pid, Duration::from_secs(15)) {
                    run(false, true);
                }
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        taskbar::PLACE => taskbar::place(&args[1..]),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => {
            cursors::restore();
            taskbar::restore();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install-wallpapers" => {
            if wallpack::local(std::path::Path::new(arg(1)), arg(2)).is_err() {
                std::process::exit(1);
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall(true, false)),
        "--uninstall-now" | "--uninstall-clean" => {
            if let Err(e) = install::uninstall(false, first == "--uninstall-clean") {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, background: bool) {
    let since = Instant::now();
    while !guard::alone() {
        if background {
            return;
        }
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, background, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, smooth_core::DISPLAY_VERSION, std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            if !background {
                install::failed(&e);
            }
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}
