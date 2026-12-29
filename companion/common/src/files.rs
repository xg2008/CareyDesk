use std::{path::Path, ptr};

/// Windows' sort key of a name: comparing two keys gives Explorer's own name order, where numbers count by value, so "2"
/// comes before "10" and "1-9" before "1-10". Not `StrCmpLogicalW`: it answers in a circle for digits like `²`
/// ("11" < "²" < "9" < "11"), and a sort that notices panics, which ends the process.
pub fn name_key(s: &str) -> Vec<u8> {
    use windows_sys::Win32::Globalization::{LCMAP_SORTKEY, LCMapStringEx, NORM_IGNORECASE, SORT_DIGITSASNUMBERS};
    let u: Vec<u16> = s.encode_utf16().collect();
    // SAFETY: the source is `u.len()` characters long; for a sort key the size of `to` is in bytes, and nothing is written past it.
    let map = |to: *mut u8, n: usize| unsafe {
        LCMapStringEx(ptr::null(), LCMAP_SORTKEY | NORM_IGNORECASE | SORT_DIGITSASNUMBERS, u.as_ptr(), u.len() as i32, to.cast(), n as i32, ptr::null(), ptr::null(), 0).max(0) as usize
    };
    let mut b = [0u8; 1024];
    let n = map(b.as_mut_ptr(), b.len());
    if n > 0 || u.is_empty() { return b[..n].to_vec(); }
    let mut v = vec![0; map(ptr::null_mut(), 0)]; // a very long one: ask for its size first
    if !v.is_empty() { map(v.as_mut_ptr(), v.len()); }
    v
}

/// `NUL`, `CON`, `COM1`...: in any folder Windows takes the name for a device, not a file.
pub fn is_device_name(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    matches!(n.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || n.strip_prefix("COM").or_else(|| n.strip_prefix("LPT")).is_some_and(|d| matches!(d, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

/// Registers a file path in Windows' Recent items (`%APPDATA%\Microsoft\Windows\Recent`),
/// so it shows up immediately under Recents in both File Explorer and `rust-explorer`.
pub fn add_to_recent(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHAddToRecentDocs(flags: u32, pv: *const core::ffi::c_void);
    }
    const SHARD_PATHW: u32 = 3;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe { SHAddToRecentDocs(SHARD_PATHW, wide.as_ptr().cast()) };
}
