//! Validate the entire embedded archive before stopping or replacing anything.
use smooth_platform::{tools, util};
use std::{
    fs,
    io::{self, Cursor, Read},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
const FILES: &[&str] = &["CareyDesk.exe", "LICENSE", "README.md", "careydesk.ico", "careydock_crown.ico", "workbench_w.ico", "mediadock_m.ico"];

pub fn read(bytes: &[u8], mut accept: impl FnMut(&str, &[u8]) -> Result<()>) -> Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let files = FILES.iter().map(|n| n.to_string()).chain(tools::COMPANIONS.iter().chain(tools::NOTICES).map(|n| format!("tools/{n}")));
    if archive.len() != FILES.len() + tools::COMPANIONS.len() + tools::NOTICES.len() {
        return Err("安装包文件数量不符".into());
    }
    for name in files {
        let mut entry = archive.by_name(&name)?;
        if !(1..=64 << 20).contains(&entry.size()) || !entry.is_file() {
            return Err(format!("安装包文件异常 {name}").into());
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if data.len() as u64 != entry.size() {
            return Err("安装包不完整".into());
        }
        accept(&name, &data)?;
    }
    Ok(())
}

pub fn verify() -> Result<()> {
    read(ZIP, |name, data| {
        println!("{}  {name}", util::sha256(data));
        Ok(())
    })
}

pub fn check_path(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 => Err(format!("路径不能为链接 {}", path.display()).into()),
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub fn deploy(bytes: &[u8], target: &Path, tools: bool, main_only: bool, prepare: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    check_path(target)?;
    check_path(&target.join("tools"))?;
    fs::create_dir_all(target)?;
    let stage = target.join(format!(".setup-{}", windows::core::GUID::new()?.to_u128()));
    fs::create_dir(&stage)?;
    let result = (|| {
        fs::create_dir(stage.join("tools"))?;
        let mut names = vec![];
        read(bytes, |name, data| {
            if (!main_only || name == "CareyDesk.exe") && (tools || !name.starts_with("tools/")) {
                check_path(&target.join(name))?;
                fs::write(stage.join(name), data)?;
                names.push(name.to_owned());
            }
            Ok(())
        })?;
        prepare(&stage.join("CareyDesk.exe"))?;
        if tools && !main_only {
            fs::create_dir_all(target.join("tools"))?;
        }
        replace(target, &stage, &names)
    })();
    // Never discard a backup after an incomplete rollback.
    if !stage.join("backup").exists() || result.is_ok() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

fn replace(target: &Path, stage: &Path, names: &[String]) -> Result<()> {
    let backup = stage.join("backup");
    fs::create_dir(&backup)?;
    let mut changes: Vec<(PathBuf, Option<PathBuf>)> = vec![];
    let result = (|| -> io::Result<()> {
        for (i, name) in names.iter().enumerate() {
            let dest = target.join(name);
            let old = if dest.try_exists()? {
                if !dest.is_file() {
                    return Err(io::Error::other("目标不是普通文件"));
                }
                let old = backup.join(i.to_string());
                fs::rename(&dest, &old)?;
                Some(old)
            } else {
                None
            };
            changes.push((dest.clone(), old));
            fs::rename(stage.join(name), dest)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut failed = false;
        for (dest, old) in changes.into_iter().rev() {
            if let Some(old) = old {
                failed |= fs::rename(old, dest).is_err();
            } else if let Err(e) = fs::remove_file(dest) {
                failed |= e.kind() != io::ErrorKind::NotFound;
            }
        }
        if failed {
            return Err(format!("部分文件未能还原，备份保存在 {}", backup.display()).into());
        }
        fs::remove_dir(backup)?;
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_upgrade_and_opt_out_are_isolated_from_the_live_installation() -> Result<()> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in FILES.iter().map(|s| s.to_string()).chain(tools::COMPANIONS.iter().chain(tools::NOTICES).map(|n| format!("tools/{n}"))) {
            zip.start_file(name, zip::write::SimpleFileOptions::default())?;
            zip.write_all(env!("CARGO_PKG_VERSION").as_bytes())?;
        }
        let bytes = zip.finish()?.into_inner();
        let root = std::env::temp_dir().join(format!("CareyDesk upgrade {}", windows::core::GUID::new()?.to_u128()));
        fs::create_dir(&root)?;
        let exe = root.join("CareyDesk.exe");
        fs::write(&exe, "2.1.0")?;
        fs::write(root.join("config.toml"), "preserved")?;
        assert!(deploy(b"invalid", &root, true, false, |_| panic!("invalid payload stopped the app")).is_err());
        deploy(&bytes, &root, false, false, |helper| {
            assert_eq!(fs::read(&exe)?, b"2.1.0");
            assert_eq!(fs::read(helper)?, env!("CARGO_PKG_VERSION").as_bytes());
            Ok(())
        })?;
        assert!(!root.join("tools").exists());
        assert_eq!(fs::read(&exe)?, env!("CARGO_PKG_VERSION").as_bytes());
        deploy(&bytes, &root, true, false, |_| Ok(()))?;
        for file in tools::COMPANIONS.iter().chain(tools::NOTICES) {
            assert_eq!(fs::read(root.join("tools").join(file))?, env!("CARGO_PKG_VERSION").as_bytes());
        }
        assert_eq!(fs::read(root.join("config.toml"))?, b"preserved");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn failed_upgrade_restores_old_files_and_removes_only_new_files() {
        let root = std::env::temp_dir().join(format!("carey-setup-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let stage = root.join("stage");
        fs::create_dir(&stage).unwrap();
        fs::write(root.join("old"), "original").unwrap();
        fs::write(stage.join("old"), "new").unwrap();
        fs::write(stage.join("added"), "new").unwrap();
        fs::write(root.join("keep"), "unrelated").unwrap();
        assert!(replace(&root, &stage, &["old".into(), "added".into(), "missing".into()]).is_err());
        assert_eq!(fs::read(root.join("old")).unwrap(), b"original");
        assert_eq!(fs::read(root.join("keep")).unwrap(), b"unrelated");
        assert!(!root.join("added").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
