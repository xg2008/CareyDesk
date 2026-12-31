//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod calc;
pub mod codes;
pub mod config;
pub mod converter;
pub mod date;
pub mod dedicated;
pub mod doc_search;
pub mod edit;
pub mod feeds;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod lyrics;
pub mod pinyin;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use smooth_shapes::{color, geom, rect, Rect};
// Shared JSON reader for platform adapters using the same representation as the cache.
pub use serde_json::{from_str as parse_json, Deserializer as JsonDeserializer, Value as JsonValue};

/// The one place the product name lives.
pub const APP: &str = "CareyDesk";
pub const DISPLAY_VERSION: &str = "2.42";

#[cfg(test)]
pub(crate) fn test_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("careydesk-{label}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();
    dir
}
