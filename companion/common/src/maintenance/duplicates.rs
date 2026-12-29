use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use windows_sys::Win32::{Storage::FileSystem::*, UI::Shell::*};

type Hash = [u8; 32];
#[derive(Debug)]
pub(super) struct Group {
    pub paths: Vec<PathBuf>,
    pub size: u64,
    hash: Hash,
}
impl Group {
    pub fn reclaim(&self) -> u64 {
        self.size.saturating_mul(self.paths.len().saturating_sub(1) as u64)
    }
    fn candidates(&self) -> io::Result<(&PathBuf, &[PathBuf])> {
        self.paths.split_first().filter(|(_, rest)| !rest.is_empty()).ok_or_else(|| io::Error::other("必须保留一份"))
    }
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Relaxed) { Err(io::Error::other("已取消")) } else { Ok(()) }
}

fn open(path: &Path, size: u64, share: u32) -> io::Result<File> {
    let f = File::options().read(true).share_mode(share).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks != 1
        || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || f.metadata()?.len() != size
    {
        return Err(io::Error::other("文件已变化或存在链接"));
    }
    Ok(f)
}

fn digest(mut f: &File, size: u64, sample: bool, cancel: &AtomicBool) -> io::Result<Hash> {
    let mut hasher = Sha256::new();
    let mut buf = [0; 65536];
    if sample && size > 8192 {
        for offset in [0, size - 4096] {
            check(cancel)?;
            f.seek(SeekFrom::Start(offset))?;
            f.read_exact(&mut buf[..4096])?;
            hasher.update(&buf[..4096]);
        }
    } else {
        loop {
            check(cancel)?;
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }
    Ok(hasher.finalize().into())
}

#[derive(Default)]
pub(super) struct Progress {
    pub files: usize,
    pub hashed: usize,
    pub groups: usize,
    pub bytes: u64,
    pub skipped: usize,
}
impl Progress {
    pub fn summary(&self) -> String {
        format!(
            "已查看 {} 个文件    校验 {} 次    重复 {} 组    可回收 {}    跳过 {} 项",
            self.files,
            self.hashed,
            self.groups,
            crate::mft::human(self.bytes),
            self.skipped
        )
    }
}
pub(super) fn scan(root: &Path, cancel: &AtomicBool, mut report: impl FnMut(&Progress)) -> io::Result<(Vec<Group>, Progress)> {
    let root = std::path::absolute(root)?;
    if !root.is_dir() {
        return Err(io::Error::other("请选择文件夹"));
    }
    let mut stats = Progress::default();
    let mut sizes = HashMap::<u64, Vec<PathBuf>>::new();
    let mut stack = vec![root];
    while let Some(path) = stack.pop() {
        check(cancel)?;
        let Ok(meta) = fs::symlink_metadata(&path) else {
            stats.skipped += 1;
            continue;
        };
        if meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0 {
            stats.skipped += 1;
            continue;
        }
        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(&path) else {
                stats.skipped += 1;
                continue;
            };
            for entry in entries {
                check(cancel)?;
                match entry {
                    Ok(e) if !e.file_name().eq_ignore_ascii_case("$Recycle.Bin") => stack.push(e.path()),
                    _ => stats.skipped += 1,
                }
            }
        } else if meta.is_file() {
            stats.files += 1;
            if meta.len() > 0 {
                sizes.entry(meta.len()).or_default().push(path)
            }
            report(&stats);
        }
    }
    let mut groups = vec![];
    for (size, files) in sizes.into_iter().filter(|(_, v)| v.len() > 1) {
        let mut buckets = vec![files];
        for sample in [true, false] {
            let mut next = vec![];
            for bucket in buckets {
                let mut matches = HashMap::<Hash, Vec<PathBuf>>::new();
                for path in bucket {
                    check(cancel)?;
                    match open(&path, size, FILE_SHARE_READ).and_then(|f| digest(&f, size, sample, cancel)) {
                        Ok(hash) => matches.entry(hash).or_default().push(path),
                        Err(_) => stats.skipped += 1,
                    }
                    stats.hashed += 1;
                    report(&stats);
                }
                for (hash, mut paths) in matches.into_iter().filter(|(_, v)| v.len() > 1) {
                    if sample {
                        next.push(paths)
                    } else {
                        paths.sort();
                        let group = Group { paths, size, hash };
                        stats.groups += 1;
                        stats.bytes = stats.bytes.saturating_add(group.reclaim());
                        groups.push(group);
                        report(&stats);
                    }
                }
            }
            buckets = next;
        }
    }
    check(cancel)?;
    groups.sort_by_key(|g| std::cmp::Reverse(g.reclaim()));
    Ok((groups, stats))
}

// Hold the verified keeper without delete/write sharing throughout the shell operation.
// A stale result, UNC path or unsupported path must never fall back to remove_file.
pub(super) fn recycle(group: &Group) -> io::Result<()> {
    let (keeper, others) = group.candidates()?;
    let verify = |path: &Path, share| {
        let f = open(path, group.size, share)?;
        if digest(&f, group.size, false, &AtomicBool::new(false))? != group.hash {
            return Err(io::Error::other("文件已更改，请重新扫描"));
        }
        Ok(f)
    };
    let _guard = verify(keeper, FILE_SHARE_READ)?;
    let mut names = vec![];
    let mut locked = vec![];
    for path in others {
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        if name.len() > 260
            || name.len() < 4
            || name[1] != b':' as u16
            || unsafe { GetDriveTypeW([name[0], name[1], 92, 0].as_ptr()) } != 3
        {
            return Err(io::Error::other("仅支持本地固定磁盘的普通路径"));
        }
        locked.push(verify(path, FILE_SHARE_READ | FILE_SHARE_DELETE)?);
        names.extend(name);
    }
    names.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: names.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOF_NO_CONNECTED_ELEMENTS | FOF_NORECURSION) as _,
        ..Default::default()
    };
    if unsafe { SHFileOperationW(&mut op) } != 0 || op.fAnyOperationsAborted != 0 {
        return Err(io::Error::other("回收未完成，请重新扫描"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching_samples_are_verified_and_one_copy_is_reserved() {
        let d = std::env::temp_dir().join(format!("carey-dupes-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        let mut bytes = vec![33; 16384];
        for name in ["a", "b", "c"] {
            fs::write(d.join(name), &bytes).unwrap()
        }
        bytes[8800] = 0;
        fs::write(d.join("different-middle"), &bytes).unwrap();
        bytes[0] = 1;
        fs::write(d.join("different-head"), &bytes).unwrap();
        fs::write(d.join("small"), "hello").unwrap();
        let (mut groups, stats) = scan(&d, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!((stats.hashed, groups.len(), stats.bytes), (9, 1, 32768));
        let g = &mut groups[0];
        assert_eq!(g.candidates().unwrap().1.len(), 2);
        fs::write(&g.paths[0], "changed").unwrap();
        assert!(recycle(g).is_err());
        assert!(g.paths.iter().all(|p| p.exists()));
        g.paths.truncate(1);
        assert!(g.candidates().is_err());
        assert!(scan(&d, &AtomicBool::new(true), |_| {}).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
