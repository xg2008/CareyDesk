//! Task Manager display names and toggles for packaged startup tasks.
use super::{APP, Item};
use winrust_common::startup::apps::tasks;

// StartupTaskState of Windows

/// What `SHLoadIndirectString` needs for a text of a manifest; None: the text is no reference.
fn indirect(full: &str, text: &str) -> Option<String> {
    let key = text.strip_prefix("ms-resource:")?;
    let name = full.split('_').next()?;
    let uri = match key {
        k if k.starts_with("//") => text.to_string(),
        k if k.contains('/') => format!("ms-resource://{name}/{}", k.trim_start_matches('/')),
        k => format!("ms-resource://{name}/Resources/{k}"),
    };
    Some(format!("@{{{full}?{uri}}}"))
}

fn load_indirect(source: &str) -> Option<String> {
    #[link(name = "shlwapi", kind = "raw-dylib")]
    unsafe extern "system" {
        fn SHLoadIndirectString(source: *const u16, out: *mut u16, len: u32, reserved: *mut std::ffi::c_void) -> i32;
    }
    let mut buf = [0u16; 512];
    if unsafe { SHLoadIndirectString(super::w(source).as_ptr(), buf.as_mut_ptr(), buf.len() as u32, std::ptr::null_mut()) } < 0 {
        return None;
    }
    let text = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0)?]);
    (!text.trim().is_empty() && !text.starts_with('@')).then_some(text)
}

/// The name to show: the task's own, else the package's, else the last part of the package name ("YourPhone").
fn title(full: &str, task: &str, package: &str) -> String {
    let shown = |t: &str| match indirect(full, t) {
        Some(source) => load_indirect(&source),
        None => (!t.trim().is_empty()).then(|| t.to_string()),
    };
    shown(task).or_else(|| shown(package)).unwrap_or_else(|| {
        let name = full.split('_').next().unwrap_or(full);
        name.rsplit('.').next().unwrap_or(name).to_string()
    })
}

pub(super) fn apps() -> Vec<(String, Item)> {
    tasks().into_iter().map(|t| {
        let item = Item { name: title(&t.full, &t.title, &t.package), command: t.command(), source: APP, enabled: t.enabled };
        (t.key, item)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_names_of_a_package() {
        let full = "Microsoft.YourPhone_1.2.3.4_x64__8wekyb3d8bbwe";
        assert_eq!(indirect(full, "ms-resource:AppName").unwrap(), format!("@{{{full}?ms-resource://Microsoft.YourPhone/Resources/AppName}}"));
        assert_eq!(indirect(full, "ms-resource:Main/AppName").unwrap(), format!("@{{{full}?ms-resource://Microsoft.YourPhone/Main/AppName}}"));
        assert_eq!(indirect(full, "ms-resource://X/R/N").unwrap(), format!("@{{{full}?ms-resource://X/R/N}}"));
        assert_eq!(indirect(full, "Phone Link"), None);
        // no such package here: the text cannot be loaded, and a reference must never be shown
        assert_eq!(title(full, "ms-resource:No", "Phone Link"), "Phone Link");
        assert_eq!(title(full, "", ""), "YourPhone");
    }

    #[test]
    #[ignore = "reads the Store apps of this PC and prints them with the time it took"]
    fn live_apps() {
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let n = apps().len();
            println!("{n} startup tasks in {:?}", t.elapsed());
        }
        for (key, i) in apps() {
            println!("{} | {} | {} | {}", i.enabled, i.name, key, i.command);
        }
        let t = std::time::Instant::now();
        println!("whole list: {} in {:?}", super::super::list().len(), t.elapsed());
    }
}
