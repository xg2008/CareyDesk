//! Managed versions live beside user files. The only publication operation
//! is a same-volume atomic rename of a small pointer, even while MF holds files.
use smooth_core::release::{WALLPAPERS, WALL_LIMIT};
use smooth_platform::util::sha256;
use std::{
    fs, io,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::Win32::{Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT, System::Threading::CREATE_NO_WINDOW};

const CURRENT: &str = ".careydesk-active";
const MANIFEST: &str = "wallpapers-manifest.json";
const SUMS: &str = "WALLPAPER_SHA256SUMS.txt";
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;

fn plain(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
}

fn hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn pointer(root: &Path) -> Option<String> {
    let p = root.join(CURRENT);
    if !plain(&p) || p.metadata().ok()?.len() != 64 {
        return None;
    }
    fs::read_to_string(p).ok().filter(|s| hash(s))
}

pub fn active(root: &Path) -> Option<PathBuf> {
    let dir = root.join(format!("pack-{}", pointer(root)?));
    (plain(&dir) && dir.is_dir()).then_some(dir)
}

pub fn listed(bytes: &[u8], expected: &str) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let mut sums = text.lines().filter_map(|line| {
        let (digest, name) = line.split_once("  ")?;
        (name == WALLPAPERS).then_some(digest)
    });
    hash(expected) && sums.next().is_some_and(|s| s.eq_ignore_ascii_case(expected)) && sums.next().is_none()
}

fn validate(dir: &Path) -> io::Result<()> {
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(dir.join(MANIFEST))?)?;
    let files = manifest["files"].as_object().ok_or(INVALID)?;
    let sums = fs::read_to_string(dir.join(SUMS))?;
    if manifest["format"] != 1 || files.len() != 37 || sums.lines().count() != 38 || fs::read_dir(dir)?.count() != 39 {
        return Err(INVALID.into());
    }
    // Iterate real directory entries, never join paths from JSON or the sums file.
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|s| s.to_str()).ok_or(INVALID)?;
        if !plain(&path) || !path.is_file() {
            return Err(INVALID.into());
        }
        if name == SUMS {
            continue;
        }
        let data = fs::read(&path)?;
        let sum = sha256(&data);
        let line = format!("{sum}  {name}");
        if !hash(&sum) || !sums.lines().any(|s| s == line) {
            return Err(INVALID.into());
        }
        if name != MANIFEST {
            let record = files.get(name).ok_or(INVALID)?;
            if record["sha256"] != sum || record["bytes"] != data.len() {
                return Err(INVALID.into());
            }
        }
    }
    let marks: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("wallpaper-landmarks.json"))?)?;
    for theme in ["shadow", "whitegold"] {
        for key in ["32x9", "21x9", "16x9", "16x10", "4x3", "9x16"] {
            let k = format!("{theme}_{key}");
            if crate::gaze::Marks::parse(&marks, &k).is_none() || marks[theme] != marks[format!("{theme}_16x9")] {
                return Err(INVALID.into());
            }
        }
    }
    Ok(())
}

fn extract(zip: &Path, stage: &Path) -> io::Result<()> {
    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let status = Command::new(PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("../../../scripts/extract_wallpapers.ps1")])
        .env("CAREY_ZIP", zip)
        .env("CAREY_STAGE", stage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()?;
    if !status.success() {
        return Err(INVALID.into());
    }
    validate(stage)
}

pub fn local(path: &Path, expected: &str) -> io::Result<()> {
    if path.metadata()?.len() > WALL_LIMIT {
        return Err(INVALID.into());
    }
    install(&crate::app::file("wallpapers"), &fs::read(path)?, expected)
}

pub fn install(root: &Path, data: &[u8], expected: &str) -> io::Result<()> {
    if data.len() as u64 > WALL_LIMIT || !hash(expected) || sha256(data) != expected {
        return Err(INVALID.into());
    }
    fs::create_dir_all(root)?;
    let current = root.join(CURRENT);
    if !plain(root) || (current.symlink_metadata().is_ok() && pointer(root).is_none()) {
        return Err(INVALID.into());
    }
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let work = root.join(format!(".stage-{}-{id}", std::process::id()));
    fs::create_dir(&work)?;
    let publish = || {
        let stage = work.join("files");
        fs::create_dir(&stage)?;
        let zip = work.join("pack.zip");
        fs::write(&zip, data)?;
        extract(&zip, &stage)?;
        let dest = root.join(format!("pack-{expected}"));
        if dest.try_exists()? {
            // Never replace an existing directory or trust its self-reported hashes.
            if !plain(&dest) || fs::read(dest.join(SUMS))? != fs::read(stage.join(SUMS))? {
                return Err(INVALID.into());
            }
            validate(&dest)?;
        } else {
            fs::rename(stage, &dest)?;
        }
        let next = work.join("next");
        fs::write(&next, expected)?;
        fs::rename(next, current)
    };
    let result = publish();
    let _ = fs::remove_dir_all(work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_checksums_require_one_exact_entry() {
        let sum = "a".repeat(64);
        let line = format!("{}  {WALLPAPERS}\r\n", sum.to_uppercase());
        assert!(listed(line.as_bytes(), &sum));
        assert!(!listed(line.repeat(2).as_bytes(), &sum));
        assert!(!listed(line.replace(".zip", ".zip.exe").as_bytes(), &sum));
        assert!(!listed(line.as_bytes(), &"b".repeat(64)));
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("carey-{name}-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_archives_and_pointer_failure_preserve_custom_and_active_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp("pack");
        let root = dir.join("wallpapers");
        fs::create_dir(&root).unwrap();
        let custom = root.join("blackgold_16x9.png");
        fs::write(&custom, b"user").unwrap();
        let mut marks = serde_json::json!({});
        let mut files = serde_json::json!({});
        let mut names = vec![];
        let point = serde_json::json!({"face":[0.51,0.5],"nose":[0.51,0.55],"chin":[0.51,0.64],"left_eye":[0.45,0.43],"right_eye":[0.57,0.43]});
        for stem in ["blackgold", "whitegold", "shadow"] {
            marks[stem] = point.clone();
            for key in ["32x9", "21x9", "16x9", "16x10", "4x3", "9x16"] {
                marks[format!("{stem}_{key}")] = point.clone();
                for ext in ["png", "mp4"] {
                    let name = format!("{stem}_{key}.{ext}");
                    fs::write(dir.join(&name), b"ok").unwrap();
                    names.push(name);
                }
            }
        }
        let sidecar = "wallpaper-landmarks.json";
        fs::write(dir.join(sidecar), marks.to_string()).unwrap();
        names.push(sidecar.into());
        let mut sums = String::new();
        for name in &names {
            let data = fs::read(dir.join(name)).unwrap();
            files[name] = serde_json::json!({"bytes":data.len(),"sha256":sha256(&data)});
            sums.push_str(&format!("{}  {name}\n", sha256(&data)));
        }
        let manifest = serde_json::json!({"format":1,"files":files}).to_string();
        fs::write(dir.join(MANIFEST), &manifest).unwrap();
        sums.push_str(&format!("{}  {MANIFEST}\n", sha256(manifest.as_bytes())));
        fs::write(dir.join(SUMS), sums).unwrap();
        names.extend([MANIFEST.into(), SUMS.into()]);
        let pack = || {
            assert!(Command::new("tar.exe").current_dir(&dir).args(["-acf", "pack.zip"]).args(&names).status().unwrap().success());
            fs::read(dir.join("pack.zip")).unwrap()
        };
        let bytes = pack();
        let sum = sha256(&bytes);
        assert!(install(&root, &bytes, &"a".repeat(64)).is_err());
        let old = "b".repeat(64);
        let previous = root.join(format!("pack-{old}"));
        fs::create_dir(&previous).unwrap();
        fs::write(root.join(CURRENT), &old).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(root.join(CURRENT)).unwrap();
        assert!(install(&root, &bytes, &sum).is_err());
        assert!(root.join(format!("pack-{sum}")).is_dir());
        assert_eq!(active(&root).unwrap(), previous);
        drop(held);
        install(&root, &bytes, &sum).unwrap();
        let live = active(&root).unwrap();
        assert_ne!(live, previous);
        fs::write(dir.join(&names[0]), b"tampered").unwrap();
        let bad = pack();
        for corrupt in [&bad[..], &bytes[..100]] {
            assert!(install(&root, corrupt, &sha256(corrupt)).is_err());
            assert_eq!(active(&root).unwrap(), live);
        }
        assert_eq!(fs::read(live.join(&names[0])).unwrap(), b"ok");
        assert_eq!(fs::read(custom).unwrap(), b"user");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn real_release_archive_round_trip() {
        let Some(zip) = std::env::var_os("CAREY_WALL_ZIP") else { return };
        let zip = PathBuf::from(zip);
        let data = fs::read(&zip).unwrap();
        let sum = sha256(&data);
        assert!(listed(&fs::read(zip.with_file_name("SHA256SUMS.txt")).unwrap(), &sum));
        let root = temp("release");
        install(&root, &data, &sum).unwrap();
        validate(&active(&root).unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
