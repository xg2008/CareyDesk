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
            "wallpaper_fit",
            "secondary_full",
            "desktop_scope",
            "wallpaper",
            "wallpaper_video",
            "gaze",
            "prefer_frost",
            "group_apps",
            "drawer_groups",
            "app_order",
            "drawer_names",
            "drawer_hidden",
            "muted_badge_apps",
            "screen_plans",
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
    ("fences", &["desktop_links", "dedup_desktop", "enabled", "zones", "double_click_desktop_hide", "stack_side", "monitor_stacks"]),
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
                ("general", "name", None)
                | (
                    "bar",
                    "screen_plans" | "wallpaper_fit" | "secondary_full" | "desktop_scope" | "material_mode" | "prefer_frost" | "cursor" | "cursor_trail" | "trail_strength" | "wallpaper"
                    | "wallpaper_video" | "gaze" | "app_order",
                    None,
                )
                | ("fences", "stack_side" | "monitor_stacks", None) => continue,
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
            matches!(k.as_str(), "id" | "title" | "excluded" | "placed" | "x" | "y" | "width" | "height" | "collapsed" | "locked" | "sort" | "icon_size" | "entries" | "display_names" | "rules" | "stack_home")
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

fn portable_config(cfg: &Config) -> Result<Value, Failure> {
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
    Ok(out)
}

// Reuse the exact same allowlist and folder alias encoding for dormant displays.
fn geometry(source: &Value) -> Value {
    json!({
        "screen_plans": source["bar"]["screen_plans"],
        "zones": source["fences"]["zones"],
        "monitor_stacks": source["fences"].get("monitor_stacks").cloned().unwrap_or_else(|| json!({})),
        "layouts": source["bar"]["layouts"],
        "current_layout": source["bar"]["current_layout"]
    })
}
fn project(target: &mut Value, profile: &Value) {
    target["fences"]["zones"] = profile["zones"].clone();
    if let Some(stacks) = profile.get("monitor_stacks") {
        target["fences"]["monitor_stacks"] = stacks.clone();
    } else if let Some(obj) = target["fences"].as_object_mut() {
        obj.remove("monitor_stacks");
    }
    target["bar"]["screen_plans"] = profile.get("screen_plans").cloned().unwrap_or_else(|| json!({}));
    for k in ["layouts", "current_layout"] {
        target["bar"][k] = profile[k].clone();
    }
}
pub fn export(cfg: &Config) -> Result<Vec<u8>, Failure> {
    export_with_remote(cfg, None)
}
pub fn export_with_remote(cfg: &Config, previous: Option<&[u8]>) -> Result<Vec<u8>, Failure> {
    let mut out = portable_config(cfg)?;
    if !cfg.topology.is_empty() {
        let mut profiles = serde_json::Map::new();
        if !valid_key(&cfg.topology) {
            return Err(INVALID);
        }
        for (key, profile) in &cfg.profiles {
            if !valid_key(key) {
                return Err(INVALID);
            }
            let mut temp = Config::default();
            temp.apply_display(profile.clone());
            profiles.insert(key.clone(), geometry(&portable_config(&temp)?));
        }
        // The other workstation owns its profile. Its authenticated copy wins over stale cache.
        if let Some(bytes) = previous {
            let old: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
            if let Some(remote) = old.get("profiles") {
                for (key, value) in remote.as_object().ok_or(INVALID)? {
                    if !valid_key(key) {
                        return Err(INVALID);
                    }
                    let mut clean = json!({});
                    let mut src = old.clone();
                    project(&mut src, value);
                    copy(&src, &mut clean)?;
                    profiles.insert(key.clone(), geometry(&clean));
                }
            }
        }
        profiles.insert(cfg.topology.clone(), geometry(&out));
        out["profiles"] = Value::Object(profiles);
    }
    serde_json::to_vec(&out).map_err(|_| INVALID)
}
fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= 512 && k.bytes().all(|b| b.is_ascii_digit() || b"x_@,-".contains(&b))
}
pub fn merge(cfg: &Config, bytes: &[u8]) -> Result<Config, Failure> {
    let mut out = serde_json::to_value(cfg).map_err(|_| INVALID)?;
    let mut snapshot: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let mut local = cfg.clone();
    let mut retain_active = false;
    if let Some(map) = snapshot.as_object_mut().ok_or(INVALID)?.remove("profiles") {
        let map = map.as_object().ok_or(INVALID)?;
        for (key, value) in map {
            if !valid_key(key) {
                return Err(INVALID);
            }
            if key == &cfg.topology {
                continue;
            }
            let mut temp = Config::default();
            if let Some(p) = cfg.profiles.get(key) {
                temp.apply_display(p.clone());
            }
            let mut src = snapshot.clone();
            project(&mut src, value);
            let checked = merge(&temp, &serde_json::to_vec(&src).map_err(|_| INVALID)?)?;
            local.profiles.insert(key.clone(), checked.display_profile());
        }
        if let Some(profile) = map.get(&cfg.topology) {
            project(&mut snapshot, profile);
        } else {
            retain_active = true;
        }
    }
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
    next.profiles = local.profiles;
    if retain_active {
        next.apply_display(cfg.display_profile());
    }
    crate::profile::validate(next).map_err(|_| "快照中的快捷键或分区设置无效")
}
