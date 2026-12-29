//! Optional portable application. Only the official release asset can be installed.
use crate::{app::App, jobs::Msg, state::What, ui::Ui};
use smooth_platform::{util, web};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const ASSET: &str = "Arroxy-win-x64-Portable.exe";
pub const FILE: &str = "Arroxy.exe";
fn location(home: &Path, local: &Path) -> PathBuf {
    let installed = home.join("tools").join(FILE);
    let nearby = local.join("tools").join(FILE);
    if nearby.is_file() {
        nearby
    } else {
        installed
    }
}
pub fn cleanup(dir: &Path) -> std::io::Result<()> {
    match fs::remove_file(dir.join(FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}
fn valid_pe(b: &[u8]) -> bool {
    if !b.starts_with(b"MZ") || b.len() < 64 {
        return false;
    }
    let off = u32::from_le_bytes(b[60..64].try_into().unwrap()) as usize;
    // The official win-x64 Portable release uses an i386 self-extracting launcher.
    // Verify the PE signature, platform, executable bit and optional header in
    // addition to matching the exact asset name, length and GitHub SHA-256.
    let Some(header) = b.get(off..off + 26) else { return false };
    let word = |i: usize| u16::from_le_bytes([header[i], header[i + 1]]);
    off >= 64
        && header.starts_with(b"PE\0\0")
        && word(6) > 0
        && word(22) & 2 != 0
        && matches!((word(4), word(24)), (0x14c, 0x10b) | (0x8664, 0x20b))
        && off + 24 + word(20) as usize + word(6) as usize * 40 <= b.len()
}
fn download(path: &Path, progress: impl Fn(u8)) -> Result<(), String> {
    let json = web::get("https://api.github.com/repos/Arroxy/Arroxy/releases/latest").map_err(|e| e.to_string())?;
    let info: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let asset = info["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == ASSET)).ok_or("官方发布缺少 x64 便携版")?;
    let url = asset["browser_download_url"].as_str().filter(|s| s.starts_with("https://github.com/Arroxy/Arroxy/releases/download/") && s.ends_with(ASSET)).ok_or("下载地址无效")?;
    let size = asset["size"].as_u64().filter(|n| (64..=268435456).contains(n)).ok_or("文件大小异常")? as usize;
    let hash = asset["digest"].as_str().and_then(|s| s.strip_prefix("sha256:")).filter(|s| s.len() == 64).ok_or("发布文件缺少校验码")?;
    let mut prev = 0;
    let bytes = web::fetch(url, size, |n| {
        let pct = (n * 100 / size).min(99) as u8;
        if pct > prev {
            progress(pct);
            prev = pct;
        }
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() != size || !valid_pe(&bytes) || util::sha256(&bytes) != hash {
        return Err("文件完整性校验失败".into());
    }
    let dir = path.parent().ok_or("安装目录无效")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".Arroxy-{}.part", std::process::id()));
    let mut out = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = out.write_all(&bytes).and_then(|_| out.sync_all());
    drop(out);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|e| e.to_string())
}
impl App {
    pub fn arroxy(&mut self) {
        if self.st.video_progress.is_some() {
            self.open(What::Video, None, None);
            return;
        }
        let exe = std::env::current_exe().unwrap_or_default();
        let path = location(&crate::install::home(), exe.parent().unwrap_or(Path::new("")));
        if !path.is_file() {
            self.st.video_progress = Some(0);
            self.open(What::Video, None, None);
        } else {
            self.close(false);
        }
        let link = self.link.clone();
        util::thread("arroxy", move || {
            let result = if path.is_file() { Ok(()) } else { download(&path, |p| link.send(Msg::VideoProgress(p))) };
            // Preserve clipboard contents for paste in the portable client.
            let result = result.and_then(|_| std::process::Command::new(&path).current_dir(path.parent().unwrap()).spawn().map(|_| ()).map_err(|e| e.to_string()));
            link.send(Msg::VideoDone(result));
        });
    }
}
pub fn draw(ui: &mut Ui) {
    let mut r = ui.p.area().inset(20., 18.);
    ui.p.fill(ui.p.area(), 18., smooth_core::color::rgb(0x1D2230));
    let pct = ui.st.video_progress.unwrap_or_default();
    ui.text("正在下载 Arroxy 便携版", r.cut_top(36.), 15., 600, smooth_core::color::rgb(0xffffff));
    ui.text(&format!("GitHub 官方发布     {pct}%"), r.cut_top(28.), 12., 400, smooth_core::color::rgb(0xc1d4ef));
    let mut line = r.cut_bottom(5.);
    ui.p.fill(line, 2., smooth_core::color::rgb(0x435068));
    line.w *= pct as f32 / 100.;
    ui.p.fill(line, 2., ui.c.accent);
}
#[test]
fn portable_lookup_and_removal() {
    let p = std::env::temp_dir().join(crate::fences::new_zone("portable").id);
    let d = p.join("tools");
    fs::create_dir_all(&d).unwrap();
    assert_eq!(location(&p, Path::new("missing")), d.join(FILE));
    fs::write(d.join(FILE), b"fixture").unwrap();
    assert_eq!(location(Path::new("missing"), &p), d.join(FILE));
    cleanup(&d).unwrap();
    cleanup(&d).unwrap();
    assert!(!d.join(FILE).exists());
    fs::remove_dir(d).unwrap();
    fs::remove_dir(p).unwrap();
    assert!(!valid_pe(b"MZ"));
}
#[test]
fn portable_accepts_official_launcher_and_native_x64() {
    let mut bytes = [0u8; 512];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..68].copy_from_slice(b"PE\0\0");
    bytes[70] = 5;
    bytes[84] = 224;
    bytes[86] = 2;
    for (machine, magic) in [(0x14cu16, 0x10bu16), (0x8664, 0x20b)] {
        bytes[68..70].copy_from_slice(&machine.to_le_bytes());
        bytes[88..90].copy_from_slice(&magic.to_le_bytes());
        assert!(valid_pe(&bytes));
        assert!(!valid_pe(&bytes[..100]));
    }
    if let Some(p) = std::env::var_os("CAREY_TEST_PORTABLE") {
        assert!(valid_pe(&std::fs::read(p).unwrap()));
    }
}
