use super::{Failure, INVALID};
use serde_json::{json, Value};
use smooth_core::config::Config;

// Keep the export and restore allowlists identical. New Config fields stay local.
const SECTIONS: &[(&str, &[&str])] = &[
    ("general", &["name", "size", "music_player", "desktop_enabled", "desktop_key", "topmost_enabled", "topmost_key", "win_key", "alt_tab", "media_keys", "clips_key", "clock", "week_starts_monday"]),
    ("search", &["double_ctrl_enabled", "double_ctrl_ms"]),
    ("look", &["theme", "glass", "preset", "tint", "accent", "font", "style", "speed", "marquee", "album_colour"]),
    (
        "top_bar",
        &[
            "enabled",
            "all_screens",
            "reserve_space",
            "hide_in_fullscreen",
            "island_enabled",
            "island_style",
            "island_lyrics",
            "privacy_dots",
            "show_search",
            "show_desktop_corner",
            "auto_dedup_bottom_status",
            "route_alerts_to_island",
        ],
    ),
    (
        "bar",
        &[
            "drawer_columns",
            "icon_style",
            "material_mode",
            "cursor",
            "cursor_trail",
            "trail_strength",
            "wallpaper",
            "gaze",
            "prefer_frost",
            "group_apps",
            "drawer_groups",
            "app_order",
            "drawer_names",
            "drawer_hidden",
            "muted_badge_apps",
            "layouts",
            "current_layout",
            "pins",
            "drawer_pins",
            "categories",
            "edge",
            "order",
            "all_screens",
            "floating_panels",
            "hide",
            "reserve_space",
            "icon_size",
            "magnify",
            "labels",
            "disk",
            "hide_in_fullscreen",
            "follow_mouse",
            "apps_on",
        ],
    ),
    ("fences", &["desktop_links", "dedup_desktop", "enabled", "zones", "double_click_desktop_hide"]),
];
// App identities may be package IDs or machine-specific paths. Check both keys
// and values, including nested category, layout and project shortcut lists.
fn local_only(value: &str) -> bool {
    let s = value.trim();
    s.starts_with(['/', '\\'])
        || s.contains(":\\")
        || s.contains(":/")
        || s.contains("\\\\")
        || s.contains(" /Users/")
        || s.contains(" /home/")
        || ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"].iter().any(|prefix| s.contains(prefix))
}

fn portable(value: &mut Value) {
    let local = |v: &Value| v.as_str().is_some_and(local_only);
    match value {
        Value::String(s) if local_only(s) => s.clear(),
        Value::Array(a) => {
            a.retain(|v| !local(v));
            a.iter_mut().for_each(portable);
        }
        Value::Object(o) => {
            o.retain(|k, _| !local_only(k));
            o.values_mut().for_each(portable);
        }
        _ => {}
    }
}

fn copy(from: &Value, to: &mut Value) -> Result<(), Failure> {
    for &(section, keys) in SECTIONS {
        for &key in keys {
            // Missing fields from older snapshots must not reset newer local preferences.
            let mut value = match (section, key, from[section].get(key)) {
                (_, _, Some(value)) => value.clone(),
                ("general", "name", None) | ("bar", "material_mode" | "prefer_frost" | "cursor" | "cursor_trail" | "trail_strength" | "wallpaper" | "gaze" | "app_order", None) => continue,
                ("bar", "icon_style", None) => from[section].get("jelly_icons").ok_or(INVALID)?.clone(),
                _ => return Err(INVALID),
            };
            if value.as_str().is_some_and(local_only) {
                // Supply a valid empty value when exporting, keep the receiver's value on import.
                if to[section].get(key).is_some() {
                    continue;
                }
            }
            portable(&mut value);
            to[section][key] = value;
        }
    }
    for zone in to["fences"]["zones"].as_array_mut().ok_or(INVALID)? {
        zone.as_object_mut().ok_or(INVALID)?.retain(|k, _| {
            matches!(k.as_str(), "id" | "title" | "excluded" | "placed" | "x" | "y" | "width" | "height" | "collapsed" | "locked" | "icon_size" | "entries" | "display_names" | "rules")
        });
    }
    Ok(())
}
// Sync a label between matching bound folders without exporting either machine's path.
// Ambiguous basenames are local-only. Relative entry keys already travel as-is.
fn alias_key(path: &str) -> String {
    let leaf = path.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    format!("folder:{}", smooth_platform::util::sha256(leaf.as_bytes()))
}

fn bindings(zone: &smooth_core::config::DesktopFenceZone) -> std::collections::BTreeMap<String, Option<&String>> {
    let mut ids = std::collections::BTreeMap::new();
    for path in zone.folder_paths.iter().chain(&zone.entries).chain(zone.display_names.keys()).filter(|p| local_only(p)) {
        let entry = ids.entry(alias_key(path)).or_insert(Some(path));
        if *entry != Some(path) {
            *entry = None;
        }
    }
    ids
}

pub fn export(cfg: &Config) -> Result<Vec<u8>, Failure> {
    let mut out = json!({});
    let mut source = serde_json::to_value(cfg).map_err(|_| INVALID)?;
    for (i, zone) in cfg.fences.zones.iter().enumerate() {
        for (key, path) in bindings(zone) {
            if let Some(label) = path.and_then(|p| zone.display_names.get(p)) {
                source["fences"]["zones"][i]["display_names"][key] = json!(label);
            }
        }
    }
    copy(&source, &mut out)?;
    serde_json::to_vec(&out).map_err(|_| INVALID)
}
pub fn merge(cfg: &Config, bytes: &[u8]) -> Result<Config, Failure> {
    let mut out = serde_json::to_value(cfg).map_err(|_| INVALID)?;
    let snapshot: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    copy(&snapshot, &mut out)?;
    let mut next: Config = serde_json::from_value(out).map_err(|_| INVALID)?;
    // Local launch paths never travel with a snapshot. Keep this device's bindings.
    fn keep_paths(next: &mut Vec<String>, old: &[String]) {
        for (i, path) in old.iter().enumerate().filter(|(_, p)| local_only(p)) {
            next.insert(i.min(next.len()), path.clone());
        }
    }
    if local_only(&cfg.general.music_player) && next.general.music_player.is_empty() {
        next.general.music_player.clone_from(&cfg.general.music_player);
    }
    let (bar, old) = (&mut next.bar, &cfg.bar);
    for (new, local) in [(&mut bar.pins, &old.pins), (&mut bar.drawer_pins, &old.drawer_pins)] {
        if let Some(ids) = local {
            if ids.iter().any(|id| local_only(id)) {
                keep_paths(new.get_or_insert_with(Vec::new), ids);
            }
        }
    }
    if snapshot["bar"].get("app_order").is_some() {
        keep_paths(&mut bar.app_order, &old.app_order);
    }
    keep_paths(&mut bar.drawer_hidden, &old.drawer_hidden);
    keep_paths(&mut bar.muted_badge_apps, &old.muted_badge_apps);
    for (new, local) in [(&mut bar.drawer_groups, &old.drawer_groups), (&mut bar.drawer_names, &old.drawer_names)] {
        new.extend(local.iter().filter(|(id, _)| local_only(id)).map(|(id, v)| (id.clone(), v.clone())));
    }
    for cat in &mut bar.categories {
        if let Some(local) = old.categories.iter().find(|c| c.slot == cat.slot) {
            keep_paths(&mut cat.apps, &local.apps);
        }
    }
    for (name, cells) in &mut bar.layouts {
        if let Some(local) = old.layouts.get(name) {
            for (cell, here) in cells.iter_mut().zip(local) {
                if !cell.id.is_empty() && cell.id == here.id || cell.id.is_empty() && cell.title == here.title && cell.bounds == here.bounds {
                    if local_only(&here.id) {
                        cell.id.clone_from(&here.id);
                    }
                    if local_only(&here.exe) {
                        cell.exe.clone_from(&here.exe);
                    }
                }
            }
        }
    }
    for (i, z) in next.fences.zones.iter_mut().enumerate() {
        let mut names = std::mem::take(&mut z.display_names);
        if let Some(local) = cfg.fences.zones.iter().find(|old| old.id == z.id) {
            z.folder_path.clone_from(&local.folder_path);
            z.storage_root.clone_from(&local.storage_root);
            z.folder_paths.clone_from(&local.folder_paths);
            z.desktop_link.clone_from(&local.desktop_link);
            keep_paths(&mut z.entries, &local.entries);
            keep_paths(&mut z.excluded, &local.excluded);
            if snapshot["fences"]["zones"][i].get("display_names").is_none() {
                z.display_names.clone_from(&local.display_names);
            } else {
                for (key, path) in bindings(local) {
                    if let (Some(path), Some(label)) = (path, names.remove(&key)) {
                        z.display_names.insert(path.clone(), label);
                    }
                }
                for (path, label) in &local.display_names {
                    if local_only(path) {
                        z.display_names.entry(path.clone()).or_insert_with(|| label.clone());
                    }
                }
            }
        }
        z.display_names.extend(names.into_iter().filter(|(k, _)| !k.starts_with("folder:")));
    }
    crate::profile::validate(next).map_err(|_| "快照中的快捷键或分区设置无效")
}
