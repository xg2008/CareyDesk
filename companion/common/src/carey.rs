//! Read-only access to the desktop's settings. No system file associations.
use std::path::{Path, PathBuf};

pub const PV_EXTS: [&str; 11] = ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"];

fn config() -> Option<toml::Table> {
    let file = if let Some(root) = std::env::var_os("SMOOTH_HOME") {
        PathBuf::from(root).join("config.toml")
    } else {
        ["LOCALAPPDATA", "APPDATA"].iter()
            .filter_map(|key| std::env::var_os(key).filter(|s| !s.is_empty()))
            .map(|root| PathBuf::from(root).join("CareyDesk").join("config.toml"))
            .find(|p| p.is_file())?
    };
    std::fs::read_to_string(file).ok()?.parse().ok()
}

fn viewer_enabled(config: Option<&toml::Table>) -> bool {
    config
        .and_then(|table| table.get("tools"))
        .and_then(|tools| tools.get("photo_viewer_default"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true)
}

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str())
        .is_some_and(|ext| PV_EXTS.iter().any(|known| known.eq_ignore_ascii_case(ext)))
}

fn viewer_for(exe: &Path, config: Option<&toml::Table>) -> Option<PathBuf> {
    let viewer = exe.with_file_name("CareyPhoto.exe");
    (viewer_enabled(config) && viewer.is_file()).then_some(viewer)
}

pub fn open_photo(path: &Path) -> bool {
    if !is_image(path) { return false; }
    // Re-read on activation so an open Files window follows a settings change.
    std::env::current_exe().ok()
        .and_then(|exe| viewer_for(&exe, config().as_ref()))
        .is_some_and(|viewer| std::process::Command::new(viewer).arg(path).spawn().is_ok())
}

fn accent(text: &str) -> Option<u32> {
    if text == "windows" {
        let mut color = 0;
        let mut opaque = 0;
        if unsafe { windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut color, &mut opaque) } >= 0 {
            return Some(color.swap_bytes() >> 8);
        }
    }
    let hex = text.trim_start_matches('#');
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    (hex.len() == 6).then_some(rgb.swap_bytes() >> 8)
}

fn look(table: Option<&toml::Table>) -> (Option<bool>, Option<u32>) {
    let value = |key: &str| table?.get("look")?.get(key)?.as_str();
    let light = match value("theme") {
        Some("dark") => Some(false),
        Some("light") => Some(true),
        _ => None,
    };
    (light, value("accent").and_then(accent))
}

pub(crate) fn appearance() -> (Option<bool>, Option<u32>) {
    look(config().as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_look_uses_colorref_order_and_preserves_auto() {
        for (theme, expected) in [("auto", None), ("dark", Some(false)), ("light", Some(true))] {
            let config = format!("[look]\ntheme='{theme}'\naccent='#123456'").parse().unwrap();
            assert_eq!(look(Some(&config)), (expected, Some(0x563412)));
        }
        assert_eq!(look(None), (None, None));
        assert_eq!(accent(""), None);
    }

    #[test]
    fn image_extensions_are_case_insensitive_and_exact() {
        for ext in PV_EXTS {
            assert!(is_image(Path::new(&format!("中文 照片.{}", ext.to_uppercase()))));
        }
        for file in ["x.jpg.exe", "jpg", "note.txt", "a.zip"] {
            assert!(!is_image(Path::new(file)));
        }
    }

    #[test]
    fn viewer_requires_a_sibling_and_honors_only_the_tools_switch() {
        let root = std::env::temp_dir().join(format!("carey-photo-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let files = root.join("CareyFiles.exe");
        let photo = root.join("CareyPhoto.exe");
        assert_eq!(viewer_for(&files, None), None);
        std::fs::write(&photo, []).unwrap();
        assert_eq!(viewer_for(&files, None), Some(photo.clone()));
        for (text, enabled) in [
            ("[tools]", true),
            ("[look]\nphoto_viewer_default = false", true),
            ("[tools]\nphoto_viewer_default = true", true),
            ("[tools]\nphoto_viewer_default = false", false),
        ] {
            assert_eq!(viewer_for(&files, Some(&text.parse().unwrap())).is_some(), enabled);
        }
        std::fs::remove_file(photo).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
