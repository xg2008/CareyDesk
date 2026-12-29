use super::{Failure, INVALID};
use serde_json::{json, Value};
use smooth_core::config::Config;

// Keep the export and restore allowlists identical. New Config fields stay local.
const SECTIONS: &[(&str, &[&str])] = &[
    ("general", &["size", "music_player", "desktop_enabled", "desktop_key", "topmost_enabled", "topmost_key", "win_key", "alt_tab", "media_keys", "clips_key", "clock", "week_starts_monday"]),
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
            "prefer_frost",
            "group_apps",
            "drawer_groups",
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
    ("fences", &["default_project_fence_root", "desktop_links", "dedup_desktop", "enabled", "zones", "double_click_desktop_hide"]),
];
fn copy(from: &Value, to: &mut Value) -> Result<(), Failure> {
    for &(section, keys) in SECTIONS {
        for &key in keys {
            // Older snapshots predate material preferences. Preserve the local
            // preference and let Bar's legacy bool decoder upgrade the icon style.
            if section == "bar" && from[section].get(key).is_none() {
                match key {
                    "material_mode" | "prefer_frost" => continue,
                    "icon_style" => {
                        to[section][key] = from[section].get("jelly_icons").ok_or(INVALID)?.clone();
                        continue;
                    }
                    _ => {}
                }
            }
            to[section][key] = from[section].get(key).ok_or(INVALID)?.clone();
        }
    }
    for zone in to["fences"]["zones"].as_array_mut().ok_or(INVALID)? {
        zone.as_object_mut().ok_or(INVALID)?.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "title" | "folder_path" | "storage_root" | "excluded" | "folder_paths" | "placed" | "x" | "y" | "width" | "height" | "collapsed" | "locked" | "icon_size" | "entries" | "rules"
            )
        });
    }
    Ok(())
}
pub fn export(cfg: &Config) -> Result<Vec<u8>, Failure> {
    let mut out = json!({});
    copy(&serde_json::to_value(cfg).map_err(|_| INVALID)?, &mut out)?;
    serde_json::to_vec(&out).map_err(|_| INVALID)
}
pub fn merge(cfg: &Config, bytes: &[u8]) -> Result<Config, Failure> {
    let mut out = serde_json::to_value(cfg).map_err(|_| INVALID)?;
    copy(&serde_json::from_slice(bytes).map_err(|_| INVALID)?, &mut out)?;
    let mut next: Config = serde_json::from_value(out).map_err(|_| INVALID)?;
    for z in &mut next.fences.zones {
        if let Some(local) = cfg.fences.zones.iter().find(|old| old.id == z.id && old.root() == z.root()) {
            z.desktop_link.clone_from(&local.desktop_link);
        }
    }
    crate::profile::validate(next).map_err(|_| "快照中的快捷键或分区设置无效")
}
