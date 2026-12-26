//! Regression coverage for the public build and migration of existing desktop layouts.
use smooth_core::config::{Bar, Config, CustomCategory, Glass, Island};
use smooth_core::release::{Memory, Version, REPO};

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
    let mut m = Memory { ran: "2.3.5".into(), ..Default::default() };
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
