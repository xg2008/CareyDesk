//! Durable pin normalization, deleted-shortcut self-healing, and safe launch resolution.
use smooth_core::config::{Bar, LaunchTarget};
use smooth_platform::apps::{self, App as InstalledApp, LinkInfo};
use smooth_platform::util;
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOutcome {
    pub repaired: Option<String>,
    pub ok: bool,
    pub reason: String,
}

pub fn is_local_path(id: &str) -> bool {
    let s = id.trim();
    s.contains(":\\") || s.starts_with("\\\\")
}

pub fn is_lnk_path(id: &str) -> bool {
    is_local_path(id) && Path::new(id.trim()).extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn is_exe_path(path: &str) -> bool {
    path.trim().to_ascii_lowercase().ends_with(".exe")
}

/// AUMIDs that are unsafe to map to because multiple entries share them with conflicting targets
/// or because an Electron wrapper claims them.
pub fn conflicted_aumids(apps: &[InstalledApp]) -> HashSet<String> {
    let mut first_target: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut bad = HashSet::new();
    for app in apps {
        if app.id.is_empty() || is_local_path(&app.id) {
            continue;
        }
        let key = app.id.to_ascii_lowercase();
        if crate::careydesk::is_electron_wrapper(&app.name, &app.target) {
            bad.insert(key.clone());
        }
        if app.target.is_empty() {
            continue;
        }
        match first_target.get(&key) {
            None => {
                first_target.insert(key, app.target.clone());
            }
            Some(prev) if !prev.eq_ignore_ascii_case(&app.target) => {
                bad.insert(key);
            }
            _ => {}
        }
    }
    bad
}

/// Normalize a single pin ID inside `bar` using live OS resolvers.
pub fn normalize_pin(bar: &mut Bar, id: &str, apps: &[InstalledApp]) -> String {
    normalize_pin_with(bar, id, apps, apps::resolve_link, |p| Path::new(p).is_file())
}

/// Normalize a `.lnk` pin ID inside `bar`:
/// - Arg-less `.lnk` pointing to an existing real non-script-host `.exe` => atomically rewrite to that `.exe` path.
/// - Parameterized `.lnk` or script-host/script target => keep ID and persist `{ exe, args, workdir, name }` into `bar.pin_targets`.
pub fn normalize_pin_with(
    bar: &mut Bar,
    id: &str,
    _apps: &[InstalledApp],
    resolve: impl Fn(&str) -> Option<LinkInfo>,
    file_exists: impl Fn(&str) -> bool,
) -> String {
    if !is_lnk_path(id) || !file_exists(id) {
        return id.to_string();
    }
    let Some(info) = resolve(id) else {
        return id.to_string();
    };
    let target = info.target.trim().to_string();
    if target.is_empty() {
        return id.to_string();
    }
    let args = info.args.trim().to_string();
    let workdir = info.workdir.trim().to_string();
    let stem = util::file_stem(id);
    let plain_exe = is_exe_path(&target) && args.is_empty() && !apps::is_script_host_or_script(&target) && file_exists(&target);
    if plain_exe {
        bar.rename_app_id(id, &target);
        bar.pin_targets.remove(&target);
        return target;
    }
    if file_exists(&target) || !is_local_path(&target) {
        bar.pin_targets.insert(id.to_string(), LaunchTarget { exe: target, args, workdir, name: stem });
    }
    id.to_string()
}

/// Resolve a replacement ID for a missing local path (e.g. deleted `Desktop\T3 Code (Beta).lnk`).
pub fn heal_missing_target_with(
    id: &str,
    pin_target: Option<&LaunchTarget>,
    apps: &[InstalledApp],
    file_exists: impl Fn(&str) -> bool,
    find_by_stem: impl Fn(&str) -> Option<String>,
    discover_t3: impl Fn() -> Option<String>,
) -> Option<String> {
    if !is_local_path(id) || file_exists(id) {
        return None;
    }
    // 1. Persisted LaunchTarget
    if let Some(lt) = pin_target {
        if !lt.exe.is_empty() && file_exists(&lt.exe) {
            if lt.args.trim().is_empty() && is_exe_path(&lt.exe) && !apps::is_script_host_or_script(&lt.exe) {
                return Some(lt.exe.clone());
            }
            // Parameterized or script target still launches via pin_targets; no ID rewrite needed.
            return None;
        }
    }
    let stem = pin_target.filter(|lt| !lt.name.is_empty()).map(|lt| lt.name.clone()).unwrap_or_else(|| util::file_stem(id));
    if stem.is_empty() {
        return None;
    }
    let conflicted = conflicted_aumids(apps);
    // 2. Installed apps: prefer verified real existing .exe target (immune to AUMID collisions)
    if let Some(exe) = apps.iter().find_map(|a| {
        if crate::careydesk::is_electron_wrapper(&a.name, &a.target) || crate::careydesk::is_electron_wrapper("", &a.id) {
            return None;
        }
        let name_hit = a.name.eq_ignore_ascii_case(&stem) || util::file_stem(&a.target).eq_ignore_ascii_case(&stem);
        if name_hit && is_exe_path(&a.target) && !apps::is_script_host_or_script(&a.target) && file_exists(&a.target) {
            return Some(a.target.clone());
        }
        None
    }) {
        return Some(exe);
    }
    // Non-local UWP / Start Menu app with clean non-conflicted AUMID (only when no conflicting target exists)
    if let Some(aumid) = apps.iter().find_map(|a| {
        if is_local_path(&a.id) || crate::careydesk::is_electron_wrapper(&a.name, &a.target) {
            return None;
        }
        if a.name.eq_ignore_ascii_case(&stem) && !conflicted.contains(&a.id.to_ascii_lowercase()) && (a.target.is_empty() || (is_exe_path(&a.target) && file_exists(&a.target))) {
            return Some(a.id.clone());
        }
        None
    }) {
        return Some(aumid);
    }
    // 3. Start Menu real targets + Uninstall registry InstallLocation/DisplayIcon
    if let Some(exe) = find_by_stem(&stem) {
        if is_exe_path(&exe) && file_exists(&exe) && !crate::careydesk::is_electron_wrapper("", &exe) {
            return Some(exe);
        }
    }
    // 4. T3 on-disk discovery fallback
    if crate::careydesk::is_t3_like(&stem, id, "") {
        if let Some(exe) = discover_t3() {
            if is_exe_path(&exe) && file_exists(&exe) && !crate::careydesk::is_electron_wrapper("", &exe) {
                return Some(exe);
            }
        }
    }
    None
}

fn collect_bar_ids(bar: &Bar) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |id: &str| {
        if !id.is_empty() && seen.insert(id.to_string()) {
            out.push(id.to_string());
        }
    };
    for id in bar.pins.iter().flatten() {
        push(id);
    }
    for id in bar.drawer_pins.iter().flatten() {
        push(id);
    }
    for cat in &bar.categories {
        for id in &cat.apps {
            push(id);
        }
    }
    for id in &bar.app_order {
        push(id);
    }
    for id in bar.drawer_groups.keys() {
        push(id);
    }
    for id in bar.drawer_names.keys() {
        push(id);
    }
    for id in bar.icons.keys() {
        push(id);
    }
    for id in bar.pin_targets.keys() {
        push(id);
    }
    out
}

/// Startup & refresh-time normalization + self-healing across every app reference in `bar`.
pub fn mend_bar_links(bar: &mut Bar, apps: &[InstalledApp]) -> bool {
    mend_bar_links_with(
        bar,
        apps,
        apps::resolve_link,
        |p| Path::new(p).is_file(),
        apps::find_installed_exe_by_name,
        crate::careydesk::discover_t3_on_disk,
    )
}

pub fn mend_bar_links_with(
    bar: &mut Bar,
    apps: &[InstalledApp],
    resolve: impl Fn(&str) -> Option<LinkInfo>,
    file_exists: impl Fn(&str) -> bool,
    find_by_stem: impl Fn(&str) -> Option<String>,
    discover_t3: impl Fn() -> Option<String>,
) -> bool {
    let before = bar.clone();
    let ids = collect_bar_ids(bar);
    for id in ids {
        if !is_local_path(&id) {
            continue;
        }
        if is_lnk_path(&id) && file_exists(&id) {
            normalize_pin_with(bar, &id, apps, &resolve, &file_exists);
        } else if !file_exists(&id) {
            let pt = bar.pin_targets.get(&id).cloned();
            if let Some(new_id) = heal_missing_target_with(&id, pt.as_ref(), apps, &file_exists, &find_by_stem, &discover_t3) {
                bar.rename_app_id(&id, &new_id);
                if bar.pin_targets.get(&new_id).is_some_and(|lt| lt.args.trim().is_empty() && !apps::is_script_host_or_script(&lt.exe) && lt.exe.eq_ignore_ascii_case(&new_id)) {
                    bar.pin_targets.remove(&new_id);
                }
            }
        }
    }
    *bar != before
}

/// Click-time launch with durable `pin_targets` support, opportunistic `.lnk` normalization, and missing-target self-healing.
pub fn launch_with_heal(id: &str, admin: bool, pin_target: Option<&LaunchTarget>, apps: &[InstalledApp]) -> LaunchOutcome {
    launch_with_heal_using(
        id,
        admin,
        pin_target,
        apps,
        apps::resolve_link,
        |p| Path::new(p).exists(),
        apps::find_installed_exe_by_name,
        crate::careydesk::discover_t3_on_disk,
        apps::launch_detailed,
        apps::launch_target,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn launch_with_heal_using(
    id: &str,
    admin: bool,
    pin_target: Option<&LaunchTarget>,
    apps: &[InstalledApp],
    resolve: impl Fn(&str) -> Option<LinkInfo>,
    exists: impl Fn(&str) -> bool,
    find_by_stem: impl Fn(&str) -> Option<String>,
    discover_t3: impl Fn() -> Option<String>,
    launch_id: impl Fn(&str, bool) -> Result<(), String>,
    launch_target: impl Fn(&str, &str, &str, bool) -> Result<(), String>,
) -> LaunchOutcome {
    // 1. Persisted LaunchTarget (essential for parameterized/script shortcuts whose desktop .lnk was deleted)
    if let Some(lt) = pin_target {
        let needs_target = !lt.args.trim().is_empty() || apps::is_script_host_or_script(&lt.exe) || (is_local_path(id) && !exists(id));
        if needs_target && !lt.exe.is_empty() && (!is_local_path(&lt.exe) || exists(&lt.exe)) {
            return match launch_target(&lt.exe, &lt.args, &lt.workdir, admin) {
                Ok(()) => {
                    let repaired = (lt.args.trim().is_empty() && is_exe_path(&lt.exe) && !apps::is_script_host_or_script(&lt.exe) && !id.eq_ignore_ascii_case(&lt.exe))
                        .then(|| lt.exe.clone());
                    LaunchOutcome { repaired, ok: true, reason: String::new() }
                }
                Err(reason) => LaunchOutcome { repaired: None, ok: false, reason },
            };
        }
    }

    // 2. Local path
    if is_local_path(id) {
        if exists(id) {
            if is_lnk_path(id) {
                if let Some(info) = resolve(id) {
                    let target = info.target.trim();
                    if info.args.trim().is_empty() && is_exe_path(target) && !apps::is_script_host_or_script(target) && exists(target) {
                        return match launch_id(target, admin) {
                            Ok(()) => LaunchOutcome { repaired: Some(target.to_string()), ok: true, reason: String::new() },
                            Err(reason) => LaunchOutcome { repaired: None, ok: false, reason },
                        };
                    }
                }
            }
            return match launch_id(id, admin) {
                Ok(()) => LaunchOutcome { repaired: None, ok: true, reason: String::new() },
                Err(reason) => LaunchOutcome { repaired: None, ok: false, reason },
            };
        }
        // Missing local path: attempt click-time self-heal
        if let Some(healed) = heal_missing_target_with(id, pin_target, apps, &exists, &find_by_stem, &discover_t3) {
            return match launch_id(&healed, admin) {
                Ok(()) => LaunchOutcome { repaired: Some(healed), ok: true, reason: String::new() },
                Err(reason) => LaunchOutcome { repaired: Some(healed), ok: false, reason },
            };
        }
        return LaunchOutcome { repaired: None, ok: false, reason: "原快捷方式或目标程序已不存在".into() };
    }

    // 3. Non-local ID (AppsFolder AUMID, steam://, etc.)
    match launch_id(id, admin) {
        Ok(()) => LaunchOutcome { repaired: None, ok: true, reason: String::new() },
        Err(reason) => LaunchOutcome { repaired: None, ok: false, reason },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Bar;
    use std::cell::RefCell;

    #[test]
    fn desktop_plain_lnk_normalizes_to_real_exe_and_migrates_all_bar_maps() {
        let root = std::env::temp_dir().join(format!("careydesk-pin-norm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let desktop = root.join("Desktop");
        let app_dir = root.join("Apps").join("t3code");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&app_dir).unwrap();
        let exe = app_dir.join("T3 Code (Beta).exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let lnk = desktop.join("T3 Code (Beta).lnk");
        apps::write_link_full(&lnk, &exe.to_string_lossy(), "", &app_dir.to_string_lossy(), "T3").unwrap();

        let lnk_id = lnk.to_string_lossy().into_owned();
        let exe_id = exe.to_string_lossy().into_owned();

        let mut bar = Bar::default();
        bar.pins = Some(vec!["Gemini".into(), lnk_id.clone(), "Chrome".into()]);
        bar.drawer_pins = Some(vec![lnk_id.clone()]);
        bar.categories[5].customized = true;
        bar.categories[5].apps = vec![lnk_id.clone(), "Gemini".into()];
        bar.app_order = vec!["Chrome".into(), lnk_id.clone()];
        bar.drawer_groups.insert(lnk_id.clone(), "AI 软件".into());
        bar.drawer_names.insert(lnk_id.clone(), "我的 T3".into());
        bar.icons.insert(lnk_id.clone(), r"C:\custom\t3.png".into());

        let canonical = normalize_pin(&mut bar, &lnk_id, &[]);
        assert!(canonical.eq_ignore_ascii_case(&exe_id), "expected real exe, got {canonical}");
        assert_eq!(bar.pins.as_ref().unwrap(), &["Gemini", &canonical, "Chrome"]);
        assert_eq!(bar.drawer_pins.as_ref().unwrap(), &[canonical.clone()]);
        assert_eq!(bar.categories[5].apps, [canonical.clone(), "Gemini".into()]);
        assert_eq!(bar.app_order, ["Chrome".into(), canonical.clone()]);
        assert_eq!(bar.drawer_groups.get(&canonical).map(String::as_str), Some("AI 软件"));
        assert!(!bar.drawer_groups.contains_key(&lnk_id));
        assert_eq!(bar.drawer_names.get(&canonical).map(String::as_str), Some("我的 T3"));
        assert!(!bar.drawer_names.contains_key(&lnk_id));
        assert_eq!(bar.icons.get(&canonical).map(String::as_str), Some(r"C:\custom\t3.png"));
        assert!(!bar.icons.contains_key(&lnk_id));
        assert!(bar.pin_targets.is_empty(), "arg-less exe does not need pin_targets");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parameterized_and_vbs_shortcuts_persist_pin_targets_and_launch_after_lnk_deleted() {
        let root = std::env::temp_dir().join(format!("careydesk-pin-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let desktop = root.join("Desktop");
        let work = root.join("Work");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let tool_exe = work.join("custom_app.exe");
        let wscript_exe = work.join("wscript.exe");
        let vbs_file = work.join("start_t3.vbs");
        std::fs::write(&tool_exe, b"MZ").unwrap();
        std::fs::write(&wscript_exe, b"MZ").unwrap();
        std::fs::write(&vbs_file, b"WScript.Echo 1").unwrap();

        let args_lnk = desktop.join("Custom Profile.lnk");
        let vbs_lnk = desktop.join("T3 Script.lnk");
        apps::write_link_full(&args_lnk, &tool_exe.to_string_lossy(), "--js-flags=--max-old-space-size=8192", &work.to_string_lossy(), "Custom").unwrap();
        apps::write_link_full(&vbs_lnk, &wscript_exe.to_string_lossy(), &format!("\"{}\"", vbs_file.to_string_lossy()), &work.to_string_lossy(), "VBS").unwrap();

        let args_id = args_lnk.to_string_lossy().into_owned();
        let vbs_id = vbs_lnk.to_string_lossy().into_owned();
        let mut bar = Bar::default();
        bar.pins = Some(vec![args_id.clone(), vbs_id.clone()]);

        assert_eq!(normalize_pin(&mut bar, &args_id, &[]), args_id);
        assert_eq!(normalize_pin(&mut bar, &vbs_id, &[]), vbs_id);

        let pt_args = bar.pin_targets.get(&args_id).expect("args shortcut persisted");
        assert!(pt_args.exe.eq_ignore_ascii_case(&tool_exe.to_string_lossy()));
        assert_eq!(pt_args.args, "--js-flags=--max-old-space-size=8192");
        assert!(pt_args.workdir.eq_ignore_ascii_case(&work.to_string_lossy()));
        assert_eq!(pt_args.name, "Custom Profile");

        let pt_vbs = bar.pin_targets.get(&vbs_id).expect("vbs shortcut persisted");
        assert!(pt_vbs.exe.eq_ignore_ascii_case(&wscript_exe.to_string_lossy()));
        assert!(pt_vbs.args.contains("start_t3.vbs"));

        // Delete both desktop .lnk files!
        std::fs::remove_file(&args_lnk).unwrap();
        std::fs::remove_file(&vbs_lnk).unwrap();
        assert!(!args_lnk.exists() && !vbs_lnk.exists());

        // Startup mending must keep them intact because pin_targets points to existing executables.
        assert!(!mend_bar_links(&mut bar, &[]));

        // Click-time launch must still launch via { exe, args, workdir } without needing the deleted .lnk.
        let calls: RefCell<Vec<(String, String, String)>> = RefCell::new(vec![]);
        for id in [&args_id, &vbs_id] {
            let outcome = launch_with_heal_using(
                id,
                false,
                bar.pin_targets.get(id),
                &[],
                apps::resolve_link,
                |p| Path::new(p).exists(),
                |_| None,
                || None,
                |_, _| panic!("should use launch_target via pin_targets"),
                |exe, args, workdir, _| {
                    calls.borrow_mut().push((exe.into(), args.into(), workdir.into()));
                    Ok(())
                },
            );
            assert!(outcome.ok && outcome.repaired.is_none(), "{outcome:?}");
        }
        let calls = calls.into_inner();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].0.eq_ignore_ascii_case(&tool_exe.to_string_lossy()));
        assert_eq!(calls[0].1, "--js-flags=--max-old-space-size=8192");
        assert!(calls[0].2.eq_ignore_ascii_case(&work.to_string_lossy()));
        assert!(calls[1].0.eq_ignore_ascii_case(&wscript_exe.to_string_lossy()));
        assert!(calls[1].1.contains("start_t3.vbs"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn conflicted_aumid_never_maps_to_wrong_electron_program() {
        let electron_exe = r"C:\old\electron\electron.exe";
        let real_t3_exe = r"C:\Users\carey\AppData\Local\Programs\t3code\T3 Code (Beta).exe";
        let desktop_lnk = r"C:\Users\carey\Desktop\T3 Code (Beta).lnk";

        // Simulate home PC bug: Electron.lnk and T3 Code (Beta).lnk share com.t3tools.t3code
        let installed = vec![
            InstalledApp { id: "com.t3tools.t3code".into(), name: "Electron".into(), target: electron_exe.into(), ..Default::default() },
            InstalledApp { id: "com.t3tools.t3code".into(), name: "T3 Code (Beta)".into(), target: real_t3_exe.into(), ..Default::default() },
        ];
        assert!(conflicted_aumids(&installed).contains("com.t3tools.t3code"));

        // 1. Deleted Desktop\T3 Code (Beta).lnk heals to real_t3_exe, NOT com.t3tools.t3code and NOT electron.exe
        let healed = heal_missing_target_with(
            desktop_lnk,
            None,
            &installed,
            |p| p.eq_ignore_ascii_case(real_t3_exe) || p.eq_ignore_ascii_case(electron_exe),
            |_| None,
            || Some(real_t3_exe.into()),
        );
        assert_eq!(healed.as_deref(), Some(real_t3_exe));

        // 2. tasks::mend must NOT rewrite real_t3_exe into conflicted com.t3tools.t3code,
        //    and must heal a conflicted com.t3tools.t3code pin to real_t3_exe.
        let pairs: Vec<(&str, &str)> = installed.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        assert_eq!(smooth_core::tasks::mend(&[real_t3_exe.into()], &[], &pairs), vec![real_t3_exe.to_string()]);
        assert_eq!(smooth_core::tasks::mend(&["com.t3tools.t3code".into()], &[], &pairs), vec![real_t3_exe.to_string()]);

        // 3. Window matching for T3 Code (Beta).exe must NOT bind to Electron entry.
        assert_eq!(smooth_core::tasks::match_app("com.t3tools.t3code", real_t3_exe, &pairs), Some(1));
    }

    #[test]
    fn deleted_desktop_t3_lnk_heals_at_startup_and_on_click() {
        let deleted_lnk = r"C:\Users\carey\Desktop\T3 Code (Beta).lnk";
        let real_exe = r"C:\Users\carey\AppData\Local\Programs\t3code\T3 Code (Beta).exe";

        // Startup healing (mend_bar_links_with) via discover_t3 fallback when apps list is empty
        let mut bar = Bar::default();
        bar.pins = Some(vec![deleted_lnk.into()]);
        bar.categories[5].customized = true;
        bar.categories[5].apps = vec![deleted_lnk.into()];
        bar.drawer_names.insert(deleted_lnk.into(), "T3".into());
        bar.icons.insert(deleted_lnk.into(), r"C:\icons\t3.png".into());

        let changed = mend_bar_links_with(
            &mut bar,
            &[],
            |_| None,
            |p| p.eq_ignore_ascii_case(real_exe),
            |_| None,
            || Some(real_exe.into()),
        );
        assert!(changed);
        assert_eq!(bar.pins.as_ref().unwrap(), &[real_exe]);
        assert_eq!(bar.categories[5].apps, [real_exe]);
        assert_eq!(bar.drawer_names.get(real_exe).map(String::as_str), Some("T3"));
        assert_eq!(bar.icons.get(real_exe).map(String::as_str), Some(r"C:\icons\t3.png"));

        // Click-time healing (launch_with_heal_using) when user clicks a freshly deleted Desktop .lnk
        let launched = RefCell::new(String::new());
        let outcome = launch_with_heal_using(
            deleted_lnk,
            false,
            None,
            &[],
            |_| None,
            |p| p.eq_ignore_ascii_case(real_exe),
            |stem| stem.eq_ignore_ascii_case("T3 Code (Beta)").then(|| real_exe.into()),
            || None,
            |target, _| {
                *launched.borrow_mut() = target.into();
                Ok(())
            },
            |_, _, _, _| Ok(()),
        );
        assert_eq!(outcome, LaunchOutcome { repaired: Some(real_exe.into()), ok: true, reason: String::new() });
        assert_eq!(launched.into_inner(), real_exe);

        // When target truly does not exist anywhere, returns clear error reason
        let fail = launch_with_heal_using(
            deleted_lnk,
            false,
            None,
            &[],
            |_| None,
            |_| false,
            |_| None,
            || None,
            |_, _| Ok(()),
            |_, _, _, _| Ok(()),
        );
        assert!(!fail.ok && fail.repaired.is_none());
        assert!(fail.reason.contains("不存在"), "got {}", fail.reason);
    }
}
