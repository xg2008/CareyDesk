//! Shared Windows helpers for the CareyDesk companions, adapted from WinRust.
use std::path::PathBuf;

mod i18n;
pub mod backbuf;
pub mod crash;
pub mod deskicons;
#[cfg(feature = "dwrite")]
pub mod dwrite;
pub mod edits;
pub mod fg;
pub mod files;
pub mod icons;
pub mod launch;
pub mod live_wallpaper;
pub mod mft;
pub mod mft_walk;
pub mod mft_read;
pub mod mft_runs;
pub mod frames;
pub mod motion;
pub mod msg;
pub mod place;
pub mod window_memory;
pub mod proc;
pub mod reg;
pub mod scrollbar;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod startup;
pub mod storage;
pub mod style;
pub mod touch;
pub mod wallpaper;
pub mod window_list;
pub mod zip_temp;
pub mod store;
pub use carey_native as native;
pub mod carey;
pub mod panel;
pub mod maintenance;
pub mod bar_displays;
pub use i18n::{Lang, lang, oem_to_utf8, reload_lang, set_lang};


/// Console programs print the UI language, and Rust writes UTF-8: a console decodes those bytes with its output code page,
/// which is 936 on a Chinese Windows, so every non-ASCII line would come out as noise. Switch this window's output code
/// page to UTF-8. A pipe or a file is left alone: another program reads those bytes as UTF-8 anyway (rtaskmgr reads rs-du).
pub fn utf8_console() {
    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleOutputCP, STD_OUTPUT_HANDLE};
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if !h.is_null() && h != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE && GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleOutputCP(65001);
        }
    }
}

/// Loads a Windows system DLL from System32 only, never from the current directory or PATH.
pub fn load_system_dll(name: &str) -> windows_sys::Win32::Foundation::HMODULE {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }
}

/// wlanapi.dll exists. Windows Server without the Wireless LAN Service feature has none; topbar and rust-settings load it
/// only on first use (/DELAYLOAD in their build.rs) so they start there anyway (#390). Ask this before any Wlan* call:
/// a delay-loaded call into a missing DLL ends the process.
pub fn wlan_api() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| !load_system_dll("wlanapi.dll").is_null()) // stays loaded for the delay-load stubs
}

/// Other companions use CareyFiles only when installed alongside them.
pub fn file_manager() -> Option<PathBuf> {
    std::env::current_exe().ok().map(|p| p.with_file_name("CareyFiles.exe")).filter(|p| p.is_file())
}

pub fn replacement_file_manager() -> Option<PathBuf> {
    None // never take over Explorer's shell associations
}

/// "Show in folder": opens `path`'s folder with the file selected in the installed rust-explorer, else in Windows Explorer.
pub fn reveal(path: &str) {
    if path.trim().is_empty() {
        return;
    }
    match file_manager() {
        Some(rx) => { launch::executable_args(&rx, &["--select", path]); }
        None => { launch::explorer_select(path); }
    }
}

pub const THIS_PC: &str = "shell:MyComputerFolder";

pub fn is_this_pc_address(address: &str) -> bool {
    [THIS_PC, "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"]
        .iter().any(|known| address.eq_ignore_ascii_case(known))
}

/// Open the supported This PC address in the active replacement; leave other addresses alone.
pub fn open_this_pc(address: &str) -> bool {
    is_this_pc_address(address) && replacement_file_manager().is_some_and(|exe| launch::executable_args(&exe, &[THIS_PC]))
}

pub const RECYCLE_BIN: &str = "shell:RecycleBinFolder";

pub fn is_recycle_bin_address(address: &str) -> bool {
    [RECYCLE_BIN, "::{645FF040-5081-101B-9F08-00AA002F954E}", "shell:::{645FF040-5081-101B-9F08-00AA002F954E}"]
        .iter().any(|known| address.eq_ignore_ascii_case(known))
}

/// Open the Recycle Bin in the active replacement, which has a window of its own for it. Handed to explorer.exe the
/// address opens Windows Explorer's bin instead, and leaves an Explorer process behind on every click.
pub fn open_recycle_bin(address: &str) -> bool {
    is_recycle_bin_address(address) && replacement_file_manager().is_some_and(|exe| launch::executable_args(&exe, &[RECYCLE_BIN]))
}

/// The Windows build number (19045 = Windows 10 22H2, 22000 and up = Windows 11), read once. 0 if the registry will not say.
pub fn windows_build() -> u32 {
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *BUILD.get_or_init(|| reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

/// Windows 11 or later: the taskbar moved its buttons to the middle there.
pub fn win11() -> bool {
    windows_build() >= 22000
}

/// `lang!()`: the current `Lang`. `cfg!(test)` is checked in the calling crate, so its unit tests keep their Russian expectations.
#[macro_export]
macro_rules! lang {
    () => {
        if cfg!(test) { $crate::Lang::Ru } else { $crate::lang() }
    };
}

/// `en!()`: true for English only.
#[macro_export]
macro_rules! en {
    () => {
        $crate::lang!() == $crate::Lang::En
    };
}

/// `dot!()`: true where the decimal separator is a dot (English, Japanese, Chinese); Russian and Portuguese use a comma.
#[macro_export]
macro_rules! dot {
    () => {
        matches!($crate::lang!(), $crate::Lang::En | $crate::Lang::Ja | $crate::Lang::Zh | $crate::Lang::ZhTw | $crate::Lang::Ko | $crate::Lang::Ar)
    };
}

/// `t!("русский", "english", ar: "العربية", ja: "日本語", pt: "português", ..)`: a text in the current language. The named arms are
/// optional, in any order; a language without its arm shows the English text.
#[macro_export]
macro_rules! t {
    ($ru:expr, $en:expr $(, $k:ident : $v:expr)* $(,)?) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $v; } )*
            break 'text if l == $crate::Lang::Ru { $ru } else { $en };
        }
    }};
}

/// `tf!("русский {}", "english {}", ar: "العربية {}", ja: "日本語 {}", .., args...)`: format! in the current language (all templates are
/// checked at compile time). A language without its arm uses the English one.
#[macro_export]
macro_rules! tf {
    // collect the named arms one by one (a repetition cannot be followed by the format arguments)
    (@arms $ru:literal $en:literal [$($acc:tt)*] , $k:ident : $v:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [$($acc)* ($k $v)] $($rest)*)
    };
    (@arms $ru:literal $en:literal $arms:tt $($args:tt)*) => {
        $crate::tf!(@pick $ru $en $arms [$($args)*])
    };
    // the arguments travel as one tree, so that each arm can repeat them
    (@pick $ru:literal $en:literal [$(($k:ident $v:literal))*] $args:tt) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $crate::tf!(@fmt $v $args); } )*
            break 'text if l == $crate::Lang::Ru { $crate::tf!(@fmt $ru $args) } else { $crate::tf!(@fmt $en $args) };
        }
    }};
    (@fmt $f:literal [$(, $a:expr)* $(,)?]) => {
        format!($f $(, $a)*)
    };
    ($ru:literal, $en:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [] $($rest)*)
    };
}

/// The language a `t!`/`tf!` arm is named after.
#[doc(hidden)]
#[macro_export]
macro_rules! __lang {
    (ja) => { $crate::Lang::Ja };
    (pt) => { $crate::Lang::Pt };
    (zh) => { $crate::Lang::Zh };
    (cs) => { $crate::Lang::Cs };
    (tw) => { $crate::Lang::ZhTw };
    (ko) => { $crate::Lang::Ko };
    (tr) => { $crate::Lang::Tr };
    (fr) => { $crate::Lang::Fr };
    (de) => { $crate::Lang::De };
    (es) => { $crate::Lang::Es };
    (uk) => { $crate::Lang::Uk };
    (ar) => { $crate::Lang::Ar };
    (pl) => { $crate::Lang::Pl };
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_run_in_russian() {
        assert_eq!(t!("да", "yes", ar: "نعم", pl: "tak"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", ar: "{} قطعة", pl: "{} szt.", 3), "3 шт");
        assert_eq!(t!("да", "yes", ar: "نعم", ja: "はい", pt: "sim", zh: "是", uk: "так", pl: "tak"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", ar: "{} قطعة", ja: "{} 個", pt: "{} un.", zh: "{} 个", uk: "{} шт", pl: "{} szt.", 3), "3 шт");
    }

    #[test]
    fn lang_codes() {
        use super::Lang;
        assert_eq!(Lang::parse(" pt-BR "), Lang::Pt);
        assert_eq!(Lang::parse("ZH-cn"), Lang::Zh);
        assert_eq!(Lang::parse("zh_Hans"), Lang::Zh);
        assert_eq!(Lang::Zh.next(), Lang::Cs);
        assert_eq!(Lang::Cs.next(), Lang::Es);
        assert_eq!(Lang::Es.next(), Lang::De);
        assert_eq!(Lang::De.next(), Lang::Fr);
        assert_eq!(Lang::Fr.next(), Lang::Tr);
        assert_eq!(Lang::Tr.next(), Lang::ZhTw);
        assert_eq!(Lang::ZhTw.next(), Lang::Ko);
        assert_eq!(Lang::Ko.next(), Lang::Uk);
        assert_eq!(Lang::Uk.next(), Lang::Ar);
        assert_eq!(Lang::Ar.next(), Lang::Pl);
        assert_eq!(Lang::Pl.next(), Lang::En);
        assert_eq!(Lang::parse("pl-PL"), Lang::Pl);
        assert_eq!(Lang::parse("ar-SA"), Lang::Ar);
        assert_eq!(Lang::parse("ar"), Lang::Ar);
        assert_eq!(Lang::parse("uk-UA"), Lang::Uk);
        assert_eq!(Lang::parse("uk"), Lang::Uk);
        assert_eq!(Lang::parse("ko-KR"), Lang::Ko);
        assert_eq!(Lang::parse("zh-TW"), Lang::ZhTw);
        assert_eq!(Lang::parse("tr"), Lang::Tr);
        assert_eq!(Lang::parse("fr"), Lang::Fr);
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("cs-CZ"), Lang::Cs);
        assert_eq!(Lang::parse("JA"), Lang::Ja);
        assert_eq!(Lang::parse("ru"), Lang::Ru);
        assert_eq!(Lang::parse("x"), Lang::En);
        assert_eq!(Lang::Pt.next(), Lang::Zh);
    }

    #[test]
    fn the_recycle_bin_is_known_by_its_shell_name_and_its_clsid() {
        for bin in [super::RECYCLE_BIN, "SHELL:recyclebinfolder", "::{645ff040-5081-101b-9f08-00aa002f954e}", "shell:::{645FF040-5081-101B-9F08-00AA002F954E}"] {
            assert!(super::is_recycle_bin_address(bin), "{bin}");
        }
        for other in [super::THIS_PC, "shell:ControlPanelFolder", r"C:\$Recycle.Bin", ""] {
            assert!(!super::is_recycle_bin_address(other), "{other}");
        }
    }

    #[test]
    fn the_build_number_is_read() {
        // any Windows these programs run on is 10 or later; 0 would mean the registry read broke
        assert!(super::windows_build() >= 10240, "{}", super::windows_build());
        assert_eq!(super::win11(), super::windows_build() >= 22000);
    }

    #[test]
    fn load_system_dll_loads_system32_and_rejects_missing() {
        let h = super::load_system_dll("kernel32.dll");
        assert!(!h.is_null(), "kernel32.dll must load from System32");
        unsafe { windows_sys::Win32::Foundation::FreeLibrary(h) };
        assert!(super::load_system_dll("no_such_winrust_dll_4106.dll").is_null());
    }
}
