//! Stage in a new sibling on the destination volume. No path in the source
//! tree is modified by preparation, including on a sharing violation.
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Win32::{Storage::FileSystem::*, System::Com::*, UI::Shell::*},
};

type Tree = BTreeMap<PathBuf, Option<u64>>;
fn error(p: &Path, e: impl std::fmt::Display) -> String {
    format!("{} · {e}", p.display())
}
fn inventory(root: &Path) -> Result<Tree, String> {
    let mut out = Tree::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(rel) = pending.pop() {
        let p = root.join(&rel);
        let m = p.symlink_metadata().map_err(|e| error(&p, e))?;
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(error(&p, "不迁移链接、联接点或云占位符"));
        }
        if m.is_dir() {
            for e in fs::read_dir(&p).map_err(|e| error(&p, e))? {
                let item = e.map_err(|e| error(&p, e))?;
                pending.push(rel.join(item.file_name()));
            }
            out.insert(rel, None);
        } else if m.is_file() {
            out.insert(rel, Some(m.len()));
        } else {
            return Err(error(&p, "不支持此文件类型"));
        }
    }
    Ok(out)
}
fn canonical(p: &Path) -> Result<PathBuf, String> {
    p.canonicalize().map(|p| PathBuf::from(p.to_string_lossy().to_lowercase())).map_err(|e| error(p, e))
}
pub fn same(a: &Path, b: &Path) -> bool {
    a == b || canonical(a).is_ok_and(|a| canonical(b).is_ok_and(|b| a == b))
}
fn preflight(src: &Path, dest: &Path) -> Result<Tree, String> {
    let parent = dest.parent().ok_or("目标目录无效")?;
    let a = canonical(src)?;
    let b = canonical(parent)?.join(dest.file_name().ok_or("目标目录无效")?.to_string_lossy().to_lowercase());
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err(error(dest, "源与目标不得相同或互为父子目录"));
    }
    if dest.try_exists().map_err(|e| error(dest, e))? {
        return Err(error(dest, "已有同名项目，未覆盖"));
    }
    let list = inventory(src)?;
    let total = list.values().flatten().try_fold(0u64, |a, b| a.checked_add(*b)).ok_or("文件总大小超出限制")?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(parent.as_os_str()), Some(&mut free), None, None) }.map_err(|e| error(parent, e))?;
    if total > free {
        return Err(error(parent, format!("空间不足，需要 {total} 字节，可用 {free} 字节")));
    }
    Ok(list)
}
pub struct Verified {
    pub source: PathBuf,
    pub dest: PathBuf,
    tree: Tree,
    // Deny writes and deletes until publication and config persistence finish.
    locks: Vec<File>,
}
impl Verified {
    pub fn verify(&self) -> Result<(), String> {
        for p in [&self.source, &self.dest] {
            let other = inventory(p)?;
            if self.tree != other {
                let changed = self.tree.keys().chain(other.keys()).find(|k| self.tree.get(*k) != other.get(*k)).unwrap();
                return Err(error(&p.join(changed), "复制校验失败或文件已变化"));
            }
        }
        Ok(())
    }
    pub fn recycle(self) -> Result<(), String> {
        self.verify()?;
        let p = self.source;
        drop(self.locks);
        let result = unsafe { recycle_only(&p) };
        if result.is_err() || p.try_exists().unwrap_or(true) {
            return Err(error(&p, "已切换到新目录，旧目录未能放入回收站，请检查"));
        }
        Ok(())
    }
}
unsafe fn recycle_only(p: &Path) -> windows::core::Result<()> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)?;
    op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOF_NO_UI | FOFX_EARLYFAILURE)?;
    let sink: IFileOperationProgressSink = RecycleOnly.into();
    op.DeleteItem(&item, &sink)?;
    op.PerformOperations()?;
    if op.GetAnyOperationsAborted()?.as_bool() {
        return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_ABORT));
    }
    Ok(())
}

// Veto the Shell's permanent-delete fallback on media without a recycle bin.
#[windows::core::implement(IFileOperationProgressSink)]
struct RecycleOnly;
use windows::core::{Ref, Result as WinResult, HRESULT, PCWSTR};
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> WinResult<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, status: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        status.ok()
    }
    fn StartOperations(&self) -> WinResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, status: HRESULT) -> WinResult<()> {
        status.ok()
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}
pub fn prepare(source: PathBuf, dest: PathBuf) -> Result<Verified, String> {
    let tree = preflight(&source, &dest)?;
    let stage = dest.with_file_name(crate::fences::new_zone(".careydesk-stage").id);
    fs::create_dir(&stage).map_err(|e| error(&stage, e))?;
    let inner = stage.join("project");
    let mut locks = vec![];
    let work = (|| {
        for (rel, len) in &tree {
            let src = source.join(rel);
            let dst = inner.join(rel);
            if let Some(len) = len {
                // Even a reader that shares writes counts as an in-use file.
                drop(File::options().read(true).share_mode(0).open(&src).map_err(|e| error(&src, format!("无法读取或文件被占用 · {e}")))?);
                let hold = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&src).map_err(|e| error(&src, format!("无法读取或文件被占用 · {e}")))?;
                if fs::copy(&src, &dst).map_err(|e| error(&src, e))? != *len {
                    return Err(error(&src, "字节数不符"));
                }
                locks.push(hold);
            } else {
                fs::create_dir(&dst).map_err(|e| error(&dst, e))?;
            }
        }
        let mut verified = Verified { source, dest: inner.clone(), tree, locks };
        verified.verify()?;
        // MoveFileW never replaces a concurrently created file or folder.
        unsafe { MoveFileW(&HSTRING::from(inner.as_os_str()), &HSTRING::from(dest.as_os_str())) }.map_err(|e| error(&dest, e))?;
        verified.dest = dest;
        Ok(verified)
    })();
    // Only the newly-created private staging directory is eligible for cleanup.
    if work.is_err() && inner.exists() {
        let _ = fs::remove_dir_all(&inner);
    }
    let _ = fs::remove_dir(stage);
    work
}
pub fn copy_file(src: &Path, dst: &Path) -> io::Result<()> {
    let mut input = File::open(src)?;
    if !input.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut out = File::create_new(dst)?;
    if let Err(e) = io::copy(&mut input, &mut out).and_then(|_| out.sync_all()) {
        drop(out);
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_recycles_only_after_verification() {
        // The smoke test only ever recycles a fresh fixture on an explicitly selected host.
        if std::env::var_os("CAREY_TEST_RECYCLE").is_none() {
            return;
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        let base = std::env::temp_dir().join(crate::fences::new_zone("cd-recycle-test").id);
        let src = base.join("CareyDesk verification fixture");
        let dst = base.join("copy");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("sample.txt"), b"temporary").unwrap();
        let staged = prepare(src.clone(), dst.clone()).unwrap();
        staged.recycle().unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(dst.join("sample.txt")).unwrap(), b"temporary");
        fs::remove_dir_all(base).unwrap();
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    fn verify_and_abort_on_lock_or_recursion() {
        let base = std::env::temp_dir().join(crate::fences::new_zone("cd-move").id);
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("a"), b"abc").unwrap();
        fs::write(src.join("b"), b"xyz").unwrap();
        assert!(prepare(src.clone(), src.join("sub")).is_err());
        assert!(prepare(src.clone(), base.clone()).is_err());
        let lock = File::open(src.join("b")).unwrap();
        assert!(prepare(src.clone(), dst.clone()).err().unwrap().contains("b"));
        assert!(!dst.exists());
        assert_eq!(fs::read(src.join("a")).unwrap(), b"abc");
        drop(lock);
        let v = prepare(src.clone(), dst.clone()).unwrap();
        assert!(dst.join("empty").is_dir());
        assert_eq!(fs::read(dst.join("b")).unwrap(), b"xyz");
        fs::write(dst.join("a"), b"changed").unwrap();
        assert!(v.verify().is_err());
        drop(v);
        assert_eq!(fs::read(src.join("b")).unwrap(), b"xyz");
        fs::remove_dir_all(base).unwrap();
    }
}
