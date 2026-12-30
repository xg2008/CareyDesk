//! Regression coverage for the public build and migration of existing desktop layouts.
use smooth_core::config::{Bar, Config, CustomCategory, Glass, Island};
use smooth_core::release::{Memory, Version, REPO};

#[test]
fn package_resources_and_installer_agree() {
    let manifest = include_str!("../../../Cargo.toml").parse::<toml::Table>().unwrap();
    let package = &manifest["workspace"]["package"];
    assert_eq!(package["license"].as_str(), Some("GPL-3.0-only"));
    assert_eq!(package["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    let display = smooth_core::DISPLAY_VERSION;
    assert_eq!(manifest["workspace"]["metadata"]["careydesk"]["display-version"].as_str(), Some(display));
    let installer = include_str!("../../../scripts/Installer.cs");
    let resources = include_str!("../../shell/build.rs");
    assert!(installer.contains(&format!("AppVersion = \"{display}\"")));
    assert!(installer.contains(&format!("AssemblyInformationalVersion(\"{display}\")")));
    assert!(installer.contains(&format!("AssemblyFileVersion(\"{}.0\")", env!("CARGO_PKG_VERSION"))));
    for field in ["ProductVersion", "FileVersion"] {
        assert!(resources.contains(&format!("set(\"{field}\", \"{display}\")")));
    }
}

#[test]
fn legacy_profile_loads_without_losing_assignments_or_personal_data() {
    use smooth_core::{
        stash::Stash,
        store::{self, OwnEvent, Todo},
    };
    use std::fs;
    let dir = std::env::temp_dir().join(format!("careydesk-profile-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let cfg = dir.join("config.toml");
    fs::write(
        &cfg,
        r#"
[bar]
pins = ["editor.exe"]
tray_pins = ["chat.exe"]
icons = { "editor.exe" = "editor.ico" }
[[bar.categories]]
slot = "desk-custom1"
name = "旧分组"
customized = true
apps = ["editor.exe"]
[home]
media = true
todo = true
calendar = true
[feeds]
calendars = ["https://example.invalid/team.ics"]
clipboard = true
"#,
    )
    .unwrap();
    let c = Config::load(&cfg);
    assert_eq!(c.bar.categories[0].name, "旧分组");
    assert_eq!(c.bar.categories[0].apps, ["editor.exe"]);
    assert_eq!(c.bar.icons["editor.exe"], "editor.ico");
    assert_eq!(c.bar.pins.as_ref().unwrap(), &["editor.exe"]);
    assert_eq!(c.bar.tray_pins, ["chat.exe"]);
    assert!(c.home.todo && c.home.calendar && c.feeds.clipboard && c.home.media);
    assert_eq!(c.feeds.calendars, ["https://example.invalid/team.ics"]);
    assert!(c.show_home_media() && !c.bottom_status_deduped() && !c.alerts_in_top_island());
    c.save(&cfg).unwrap();
    assert_eq!(Config::load(&cfg), c);
    assert!(!cfg.with_extension("broken.toml").exists());
    let todos = dir.join("todos.json");
    let events = dir.join("events.json");
    let stash = dir.join("stash.json");
    fs::write(&todos, r#"[{"text":"待办","day":{"y":2026,"m":12,"d":28},"done":false}]"#).unwrap();
    fs::write(&events, r#"[{"title":"日程","start":120}]"#).unwrap();
    fs::write(&stash, r#"{"items":[{"id":1,"at":120,"pinned":true,"kind":{"Text":"文本"}}],"next":2}"#).unwrap();
    assert_eq!(store::load::<Vec<Todo>>(&todos)[0].text, "待办");
    assert_eq!(store::load::<Vec<OwnEvent>>(&events)[0].title, "日程");
    let saved = store::load::<Stash>(&stash);
    assert!(saved.items[0].pinned);
    assert_eq!(saved.items[0].kind, smooth_core::stash::StashKind::Text("文本".into()));
    for path in [cfg, todos, events, stash] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn new_profiles_do_not_inherit_accounts_or_feed_addresses() {
    let c = Config::default();
    assert!(c.general.name.is_empty());
    assert!(c.ai.accounts.is_empty());
    assert!(c.feeds.github.is_empty() && c.feeds.calendars.is_empty());
    assert!(!c.general.updates);
}

#[test]
fn the_fork_only_uses_its_own_release_channel() {
    assert_eq!(REPO, "xg2008/CareyDesk");
    assert_eq!(smooth_core::APP, "CareyDesk");
}

#[test]
fn version_reset_preserves_update_history_without_a_false_upgrade() {
    let Version(major, minor, patch) = Version::own();
    let mut m = Memory { ran: Version(major, minor, patch + 1).to_string(), ..Default::default() };
    assert_eq!(m.begin(Version::own()), None);
    assert_eq!(m.ran, env!("CARGO_PKG_VERSION"));
    assert_eq!(m.begin(Version::own()), None);
}

#[test]
fn a_single_chat_category_is_enabled_in_the_glass_layout() {
    let c = Config::default();
    assert_eq!(c.look.glass, Glass::Live);
    let chats: Vec<_> = c.bar.categories.iter().filter(|c| c.slot == Island::DeskChat).collect();
    assert_eq!(chats.len(), 1);
    assert!(chats[0].enabled && !chats[0].customized);
}

#[test]
fn hiding_chat_keeps_its_app_assignments() {
    let mut bar = Bar::default();
    let chat = bar.categories.iter_mut().find(|c| c.slot == Island::DeskChat).unwrap();
    chat.apps = vec!["Weixin.exe".into(), "WXWork.exe".into()];
    chat.enabled = false;
    bar.sync_category_order();
    assert!(!bar.order.contains(&Island::DeskChat));
    let chat = bar.categories.iter_mut().find(|c| c.slot == Island::DeskChat).unwrap();
    assert_eq!(chat.apps, ["Weixin.exe", "WXWork.exe"]);
    chat.enabled = true;
    bar.sync_category_order();
    assert_eq!(bar.order.iter().filter(|&&i| i == Island::DeskChat).count(), 1);
}

#[test]
fn adding_custom_categories_does_not_reuse_an_occupied_slot() {
    let mut bar = Bar::default();
    for slot in [Island::DeskCustom1, Island::DeskCustom2, Island::DeskCustom3, Island::DeskCustom4] {
        assert_eq!(bar.next_free_custom_slot(), Some(slot));
        bar.categories.push(CustomCategory { slot, ..Default::default() });
    }
    assert_eq!(bar.next_free_custom_slot(), None);
}

#[test]
fn category_order_is_stable_after_repeated_sync() {
    let mut bar = Bar::default();
    bar.categories.reverse();
    bar.sync_category_order();
    let saved = bar.order.clone();
    bar.sync_category_order();
    assert_eq!(bar.order, saved);
    let start = saved.iter().position(|&i| i == Island::Pill).unwrap() + 1;
    assert_eq!(&saved[start..start + bar.categories.len()], bar.categories.iter().map(|c| c.slot).collect::<Vec<_>>());
}

#[test]
fn migration_restores_desktop_controls_and_preserves_monitoring_widgets() {
    let mut c = Config::default();
    c.bar.order = vec![Island::Pill, Island::DeskAi, Island::DeskWork, Island::Cpu, Island::Cpu];
    c.repair();
    for widget in [Island::Pill, Island::Apps, Island::Status, Island::DeskHome, Island::Cpu, Island::DeskChat] {
        assert_eq!(c.bar.order.iter().filter(|&&i| i == widget).count(), 1);
    }
}
