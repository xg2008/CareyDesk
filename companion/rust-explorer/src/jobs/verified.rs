//! Extract to a new sibling. Keep validated files pinned until the source is
//! retired by handle. No fallback to deleting by name or recursively removing
//! a destination that may now contain unrelated files.
use super::{
    Progress, tar_rar,
    walk::{JobError, JobProduct, free_name, spawn},
};
use crate::{
    converter::{self, ConvertTarget},
    zipx,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use windows_sys::Win32::{Storage::FileSystem::*, UI::WindowsAndMessaging::*};

pub(super) struct Output<'a> {
    root: PathBuf,
    dirs: HashMap<PathBuf, File>,
    verified: Vec<File>,
    progress: &'a Progress,
    mark: Option<String>,
}

fn check(p: &Progress) -> io::Result<()> {
    if p.wait() { Ok(()) } else { Err(io::Error::other("已取消")) }
}

impl Output<'_> {
    fn pin_dir(&mut self, path: &Path) -> io::Result<()> {
        if self.dirs.contains_key(path) {
            return Ok(());
        }
        fs::create_dir(path)?;
        let f = File::options()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let m = f.metadata()?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("拒绝目录重定向"));
        }
        self.dirs.insert(path.into(), f);
        Ok(())
    }
    pub(super) fn entry(
        &mut self,
        name: &str,
        dir: bool,
        size: u64,
        expected: Option<u32>,
        reader: &mut dyn Read,
    ) -> io::Result<()> {
        check(self.progress)?;
        if name.starts_with(['/', '\\'])
            || name.contains('\0')
            || name.contains(':')
            || name.split(['/', '\\']).any(|part| part == ".." || part != "." && part.ends_with(['.', ' ']))
        {
            return Err(io::Error::other(format!("不安全的路径 {name}")));
        }
        let path = zipx::safe_path(&self.root, name).map_err(io::Error::other)?;
        let Some(path) = path else {
            if dir && size == 0 {
                return Ok(());
            }
            return Err(io::Error::other("空文件名"));
        };
        self.progress.set_current(&path);
        let parent = if dir { path.as_path() } else { path.parent().ok_or_else(|| io::Error::other("无效路径"))? };
        let mut folder = self.root.clone();
        for part in parent.strip_prefix(&self.root).map_err(io::Error::other)?.components() {
            folder.push(part);
            self.pin_dir(&folder)?;
        }
        if dir {
            if size != 0 || expected.is_some_and(|n| n != 0) || reader.read(&mut [0])? != 0 {
                return Err(io::Error::other("目录包含数据"));
            }
            return Ok(());
        }
        let mut f = File::options().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ).open(&path)?;
        let mut buf = vec![0; 128 * 1024];
        let (mut written, mut crc, mut hash) = (0u64, 0, Sha256::new());
        loop {
            check(self.progress)?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > size {
                return Err(io::Error::other("条目超出声明长度"));
            }
            f.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            crc = zipx::crc32(crc, &buf[..n]);
            self.progress.bytes.fetch_add(n as u64, Relaxed);
        }
        f.sync_all()?;
        if written != size || f.metadata()?.len() != size || expected.is_some_and(|v| v != crc) {
            return Err(io::Error::other(format!("长度或 CRC 错误 {name}")));
        }
        f.rewind()?;
        let mut actual = Sha256::new();
        loop {
            check(self.progress)?;
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            actual.update(&buf[..n]);
        }
        if actual.finalize() != hash.finalize() {
            return Err(io::Error::other(format!("回读校验失败 {name}")));
        }
        if let Some(mark) = &self.mark {
            zipx::mark::put(&path, mark)
        }
        self.verified.push(f);
        self.progress.files.fetch_add(1, Relaxed);
        Ok(())
    }
}

fn identity(file: &File) -> io::Result<(u32, u32, u32, u64, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let m = file.metadata()?;
    if info.nNumberOfLinks != 1 || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !m.is_file() {
        return Err(io::Error::other("仅支持独立的普通文件"));
    }
    Ok((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow, m.len(), m.last_write_time()))
}

pub(super) fn extract(path: &Path, p: &Progress) -> io::Result<(PathBuf, u64)> {
    check(p)?;
    let mut file =
        File::options().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let id = identity(&file)?;
    let stem = tar_rar::stem(path).unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    if stem.is_empty() || stem.ends_with(['.', ' ']) || stem.contains(':') {
        return Err(io::Error::other("压缩包名称无效"));
    }
    let root = free_name(path.parent().ok_or_else(|| io::Error::other("没有父目录"))?, &stem, true);
    let mut out = Output { root: root.clone(), dirs: HashMap::new(), verified: vec![], progress: p, mark: zipx::mark::of(path) };
    out.pin_dir(&root)?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        zipx::verified_entries(&mut file, |name, dir, size, crc, data| out.entry(name, dir, size, Some(crc), data))?;
    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z")) {
        use sevenz_rust2::{ArchiveReader, Error, Password};
        let mut archive = ArchiveReader::new(&mut file, Password::empty()).map_err(io::Error::other)?;
        let count = archive.archive().files.len();
        let mut seen = 0;
        archive
            .for_each_entries(|entry, data| {
                if entry.is_anti_item() || entry.windows_attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(Error::Other("不支持删除标记或链接".into()));
                }
                out.entry(entry.name(), entry.is_directory(), entry.size(), entry.has_crc.then_some(entry.crc as u32), data)
                    .map_err(|e| Error::Other(e.to_string().into()))?;
                seen += 1;
                Ok(true)
            })
            .map_err(io::Error::other)?;
        if seen != count {
            return Err(io::Error::other("7z 条目缺失"));
        }
    } else {
        if path.to_string_lossy().to_ascii_lowercase().ends_with("gz") {
            // archiveint does not verify the gzip trailer.
            let mut decoder = flate2::read::MultiGzDecoder::new(&mut file);
            let mut buf = vec![0; 131072];
            while decoder.read(&mut buf)? > 0 {
                check(p)?
            }
        }
        let checksums = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rar")) {
            Some(super::rar_checks::checksums(&mut file, p)?)
        } else {
            None
        };
        tar_rar::verified(path, &mut out, checksums)?;
    }
    if out.verified.is_empty() {
        return Err(io::Error::other("没有可验证的文件"));
    }
    check(p)?;
    drop(file);
    // archiveint opens by name and cannot share DELETE. Reopen only after the
    // reader exits, compare volume, file index, size and last-write timestamp.
    let source = File::options()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if identity(&source)? != id {
        return Err(io::Error::other("原包已变更"));
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    check(p)?;
    if unsafe {
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    drop(source);
    Ok((root, id.3))
}

pub fn save_space(h: isize, paths: &[PathBuf]) {
    let [path] = paths else { return crate::warn(h as _, "请选择一个压缩包") };
    if !path.is_file() || !super::is_archive(path) {
        return crate::warn(h as _, "请选择支持的压缩包");
    }
    let message = format!(
        "{}\n\n逐项解压并校验完整后将自动删除原压缩包释放空间，重要文件请先备份。\n需要足够空间容纳全部解压文件。失败或取消会保留原包，已写入的文件可能留在新目录中。",
        path.display()
    );
    if unsafe {
        winrust_common::native::message(
            h as _,
            crate::w(&message).as_ptr(),
            crate::w("原地省空间解压").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    } != IDYES
    {
        return;
    }
    let path = path.clone();
    spawn(h, "原地省空间解压".into(), move |p| match extract(&path, p) {
        Ok((dir, bytes)) => {
            Ok(JobProduct::Notice(format!("全部文件已校验，原压缩包已删除，释放 {bytes} 字节。\n{}", dir.display())))
        }
        Err(e) => Err(JobError { message: format!("解压未完成，保留原压缩包。\n{e}"), invalidate_undo: true }),
    });
}

pub fn convert(h: isize, paths: Vec<PathBuf>, target: ConvertTarget) {
    spawn(h, "快捷转换格式".into(), move |p| {
        p.total_files.store(paths.len() as u64, Relaxed);
        let err = |e: converter::ConvertError| JobError { message: format!("转换失败  {e}"), invalidate_undo: true };
        if target == ConvertTarget::Pdf {
            let result = converter::images_to_pdf(&paths, None).map_err(err)?;
            p.files.store(result.pages as u64, Relaxed);
            return Ok(JobProduct::Notice(format!("已生成 {} 页 PDF\n{}", result.pages, result.path.display())));
        }
        let mut saved = vec![];
        for path in paths {
            if !p.wait() {
                break;
            }
            p.set_current(&path);
            let result = converter::convert_file(&path, target, None).map_err(err)?;
            saved.push(result.path);
            p.files.fetch_add(1, Relaxed);
        }
        Ok(JobProduct::Notice(format!(
            "已转换 {} 张图片，保存到原目录。\n{}",
            saved.len(),
            saved.first().map_or(String::new(), |p| p.display().to_string())
        )))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn zip(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join("archive.zip");
        let mut w = zipx::Writer::new(File::create_new(&path).unwrap());
        w.add_prepared(zipx::prepare_bytes(name.into(), &path, vec![35; 256 * 1024])).unwrap();
        w.finish().unwrap();
        path
    }
    #[test]
    fn checked_zip_retires_only_the_source_and_keeps_existing_folder() {
        let d = crate::test_dir("verified-zip");
        let path = zip(&d, "folder/图.txt");
        let size = fs::metadata(&path).unwrap().len();
        fs::create_dir(d.join("archive")).unwrap();
        let (out, released) = extract(&path, &Progress::new(String::new())).unwrap();
        assert!(!path.exists() && out != d.join("archive"));
        assert_eq!(released, size);
        assert!(fs::read(out.join("folder/图.txt")).unwrap() == vec![35; 256 * 1024]);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn damage_slip_absolute_stream_and_cancel_preserve_the_exact_archive() {
        for (i, name) in
            ["bad", "../escaped", "nested/../../escaped", "C:/outside", "/absolute", "bad:stream", "cancel"].iter().enumerate()
        {
            let d = crate::test_dir(&format!("preserve-{i}"));
            let path = zip(&d, name);
            let mut before = fs::read(&path).unwrap();
            if i == 0 {
                let central = before.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
                before[central + 16] ^= 1;
                fs::write(&path, &before).unwrap();
            }
            let p = Progress::new(String::new());
            if i == 6 {
                p.cancel.store(true, Relaxed)
            }
            assert!(extract(&path, &p).is_err(), "{name}");
            assert!(!d.join("escaped").exists());
            assert_eq!(fs::read(path).unwrap(), before);
            fs::remove_dir_all(d).unwrap();
        }
    }
    #[test]
    fn seven_zip_stream_is_verified() {
        let d = crate::test_dir("verified-7z");
        let path = d.join("demo.7z");
        let file = d.join("sample.txt");
        fs::write(&file, "ready").unwrap();
        sevenz_rust2::compress_to_path(&file, &path).unwrap();
        let (out, _) = extract(&path, &Progress::new(String::new())).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read(out.join("sample.txt")).unwrap(), b"ready");
        fs::remove_dir_all(d).unwrap();
    }
}
