//! One-click desktop fence organization and lossless undo.
//!
//! Operates on any caller-supplied desktop directory and snapshot path so both live
//! execution and isolated temporary-directory tests share the exact same engine.
use crate::fences::new_zone;
use crate::project::clean_name;
use serde::{Deserialize, Serialize};
use smooth_core::{
    config::{DesktopFenceZone as Zone, FencesCfg},
    date::Date,
    store,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const SNAPSHOT_FILE: &str = "fence-organize-undo.json";

const INSTALLER_OR_ARCHIVE_EXTS: &[&str] = &[
    "exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "iso", "cab", "dmg", "pkg",
];

const PROTECTED_NAMES: &[&str] = &["desktop.ini", "thumbs.db", ".ds_store"];
const SKIP_EXTENSIONS: &[&str] = &["lnk", "url", "pif", "tmp", "crdownload", "part"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRecord {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrganizeSnapshot {
    pub created_at: i64,
    pub desktop_root: PathBuf,
    pub before_fences: FencesCfg,
    pub moves: Vec<MoveRecord>,
    #[serde(default)]
    pub created_dirs: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizeSkip {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrganizeReport {
    pub renamed: usize,
    pub moved: usize,
    pub classified: usize,
    pub skipped: Vec<OrganizeSkip>,
    pub snapshot_saved: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoReport {
    pub restored: usize,
    pub skipped: Vec<OrganizeSkip>,
}

pub fn snapshot_exists(snapshot_path: &Path) -> bool {
    snapshot_path.is_file()
}

pub fn current_ym(local_now: i64) -> String {
    let d = Date::of(local_now);
    format!("{:02}-{:02}", (d.y.rem_euclid(100)) as u32, d.m)
}

pub fn normalize_prefix(raw: &str) -> String {
    let cleaned = clean_subject(raw);
    if cleaned.is_empty() {
        "桌面".into()
    } else {
        cleaned
    }
}

/// True when `name` already follows `YY-MM-<prefix>-<subject>`.
pub fn has_standard_prefix(name: &str) -> bool {
    let b = name.as_bytes();
    if b.len() < 8 {
        return false;
    }
    if !(b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2] == b'-' && b[3].is_ascii_digit() && b[4].is_ascii_digit() && b[5] == b'-') {
        return false;
    }
    let month = (b[3] - b'0') * 10 + (b[4] - b'0');
    if !(1..=12).contains(&month) {
        return false;
    }
    let rest = &name[6..];
    let Some((prefix, subject)) = rest.split_once('-') else {
        return false;
    };
    !prefix.trim().is_empty() && !subject.trim().is_empty()
}

fn strip_illegal(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '?' | '*' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect()
}

/// Clean a messy folder/file subject into a concise, safe Windows segment.
pub fn clean_subject(raw: &str) -> String {
    let sanitized = strip_illegal(raw);
    let collapsed = clean_name(&sanitized);
    let compact: String = collapsed.split_whitespace().collect::<Vec<_>>().join("-");
    let trimmed = compact.trim_matches(|c: char| matches!(c, '-' | '_' | '.' | ' '));
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        if ch == '-' {
            if !prev_dash {
                out.push('-');
            }
            prev_dash = true;
        } else {
            out.push(ch);
            prev_dash = false;
        }
    }
    let out = out.trim_end_matches(['.', ' ']).to_string();
    if out.is_empty() || matches!(out.to_ascii_uppercase().as_str(), "NUL" | "CON" | "PRN" | "AUX") {
        "未命名".into()
    } else {
        out
    }
}

fn split_file_stem_ext(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for compound in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if lower.ends_with(compound) && name.len() > compound.len() {
            let split = name.len() - compound.len();
            return (&name[..split], &name[split..]);
        }
    }
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => (&name[..idx], &name[idx..]),
        _ => (name, ""),
    }
}

pub fn standardize_name(raw: &str, is_dir: bool, ym: &str, prefix: &str) -> String {
    let prefix = normalize_prefix(prefix);
    if is_dir {
        if has_standard_prefix(raw) {
            return raw.to_string();
        }
        let subject = clean_subject(raw);
        format!("{ym}-{prefix}-{subject}")
    } else {
        let (stem, ext) = split_file_stem_ext(raw);
        if has_standard_prefix(stem) {
            return raw.to_string();
        }
        let subject = clean_subject(stem);
        format!("{ym}-{prefix}-{subject}{ext}")
    }
}

fn is_installer_or_archive(path: &Path, is_dir: bool) -> bool {
    if is_dir {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    INSTALLER_OR_ARCHIVE_EXTS.iter().any(|k| ext.eq_ignore_ascii_case(k))
}

fn path_eq(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn is_protected_entry(path: &Path, name: &str, cfg: &FencesCfg) -> bool {
    if name.is_empty() || name.starts_with('.') || (name.starts_with('{') && name.ends_with('}')) {
        return true;
    }
    if PROTECTED_NAMES.iter().any(|p| name.eq_ignore_ascii_case(p)) {
        return true;
    }
    if let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) {
        if SKIP_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            return true;
        }
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return true;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM};
        let attrs = meta.file_attributes();
        if attrs & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_HIDDEN.0) != 0 {
            return true;
        }
    }
    // Never touch a zone's own storage root, legacy folder_path, desktop link, or excluded entry.
    for z in &cfg.zones {
        if z.storage_root.as_deref().is_some_and(|r| path_eq(r, path))
            || z.folder_path.as_deref().is_some_and(|r| path_eq(Path::new(r), path))
            || z.desktop_link.as_deref().is_some_and(|r| path_eq(r, path))
            || z.excluded.iter().any(|e| path_eq(Path::new(e), path))
        {
            return true;
        }
    }
    false
}

fn already_assigned(path: &Path, cfg: &FencesCfg) -> bool {
    cfg.zones.iter().any(|z| {
        z.folder_paths.iter().any(|p| path_eq(Path::new(p), path))
            || z.entries.iter().any(|p| path_eq(Path::new(p), path))
            || z.storage_root.as_deref().is_some_and(|r| path_eq(r, path))
            || z.folder_path.as_deref().is_some_and(|r| path_eq(Path::new(r), path))
    })
}

fn is_packages_zone(z: &Zone) -> bool {
    let id = z.id.to_ascii_lowercase();
    let title = z.title.to_ascii_lowercase();
    id == "packages" || title.contains("安装包") || title.contains("压缩") || title.contains("package") || title.contains("installer")
}

fn semantic_score(zone: &Zone, item_lower: &str, ext_lower: &str) -> i32 {
    let mut score = 0;
    for rule in &zone.rules {
        let r = rule.trim().to_ascii_lowercase();
        if r.is_empty() {
            continue;
        }
        if let Some(ext) = r.strip_prefix('.') {
            if !ext.is_empty() && ext == ext_lower {
                score += 60;
            }
        } else if item_lower.contains(&r) {
            score += 50;
        }
    }
    let zid = zone.id.to_ascii_lowercase();
    let ztitle = zone.title.to_ascii_lowercase();
    let buckets: &[(&[&str], &[&str])] = &[
        (
            &["carey", "自研", "产品", "开发", "工具", "代码"],
            &["carey", "desk", "dock", "clash", "t3", "code", "dev", "sdk", "api", "rust", "github", "app", "tool", "自研", "产品", "工具", "开发", "源码", "插件"],
        ),
        (
            &["film", "影视", "视频", "ip", "漫剧", "工坊"],
            &["movie", "film", "video", "mv", "duck", "marvel", "journey", "西游", "漫威", "丑小鸭", "影视", "视频", "漫剧", "分镜", "素材", "配音", "工坊", "海报", "形象", "角色", "剧", "打工人", "热梗"],
        ),
        (
            &["business", "文旅", "业务", "前端", "客户", "项目"],
            &["pur", "xigang", "玺罡", "前端", "文旅", "业务", "采购", "年会", "活动", "方案", "倒计时", "工作台", "顺丰", "客户", "选座"],
        ),
        (
            &["media", "媒体", "商务", "行政", "运营", "文档"],
            &["media", "媒体", "运营", "商务", "行政", "合同", "考核", "企划", "公众号", "小红书", "抖音", "账号", "文档", "报告", "笔记", "纪要", "简历", "报价"],
        ),
    ];
    for (zone_keys, item_keys) in buckets {
        if zone_keys.iter().any(|k| zid.contains(k) || ztitle.contains(k)) {
            for k in *item_keys {
                if item_lower.contains(k) {
                    score += 25;
                }
            }
        }
    }
    if !ext_lower.is_empty() && matches!(ext_lower, "docx" | "doc" | "pdf" | "xlsx" | "xls" | "pptx" | "ppt" | "md" | "txt") {
        if ["media", "媒体", "文档", "行政", "商务"].iter().any(|k| zid.contains(k) || ztitle.contains(k)) {
            score += 12;
        }
    }
    if !ext_lower.is_empty() && matches!(ext_lower, "mp4" | "mov" | "mkv" | "png" | "jpg" | "jpeg" | "webp" | "psd" | "wav" | "mp3") {
        if ["film", "影视", "视频", "素材"].iter().any(|k| zid.contains(k) || ztitle.contains(k)) {
            score += 12;
        }
    }
    score
}

fn ensure_packages_zone(cfg: &mut FencesCfg, desktop_dir: &Path, ym: &str, prefix: &str, created_dirs: &mut Vec<PathBuf>) -> Result<usize, String> {
    if let Some(idx) = cfg.zones.iter().position(is_packages_zone) {
        if cfg.zones[idx].storage_root.is_none() {
            let folder = desktop_dir.join(format!("{ym}-{prefix}-安装包"));
            if !folder.exists() {
                fs::create_dir(&folder).map_err(|e| format!("无法创建安装包目录: {e}"))?;
                created_dirs.push(folder.clone());
            }
            cfg.zones[idx].storage_root = Some(folder);
        }
        return Ok(idx);
    }
    let title = format!("{ym}-{prefix}-安装包");
    let folder = desktop_dir.join(&title);
    if !folder.exists() {
        fs::create_dir(&folder).map_err(|e| format!("无法创建安装包目录: {e}"))?;
        created_dirs.push(folder.clone());
    }
    let mut zone = new_zone(&title);
    zone.id = "packages".into();
    zone.storage_root = Some(folder);
    cfg.zones.push(zone);
    Ok(cfg.zones.len() - 1)
}

fn target_zone_for(cfg: &mut FencesCfg, desktop_dir: &Path, item_name: &str, path: &Path, is_dir: bool, ym: &str, prefix: &str, created_dirs: &mut Vec<PathBuf>) -> Result<usize, String> {
    if is_installer_or_archive(path, is_dir) {
        return ensure_packages_zone(cfg, desktop_dir, ym, prefix, created_dirs);
    }
    let item_lower = item_name.to_ascii_lowercase();
    let ext_lower = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let best = cfg
        .zones
        .iter()
        .enumerate()
        .filter(|(_, z)| !is_packages_zone(z))
        .map(|(idx, z)| (idx, semantic_score(z, &item_lower, &ext_lower)))
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
    if let Some((idx, score)) = best {
        if score > 0 {
            return Ok(idx);
        }
    }
    if let Some(idx) = cfg.zones.iter().position(|z| !is_packages_zone(z) && (z.title.contains("收纳") || z.title.contains("工作区") || z.title.contains("行政") || z.title.contains("媒体"))) {
        return Ok(idx);
    }
    if let Some(idx) = cfg.zones.iter().position(|z| !is_packages_zone(z)) {
        return Ok(idx);
    }
    let mut zone = new_zone(&format!("{ym}-{prefix}-常用收纳"));
    zone.id = "general".into();
    cfg.zones.push(zone);
    Ok(cfg.zones.len() - 1)
}

fn unique_destination(dir: &Path, desired_name: &str, is_dir: bool, source: &Path) -> Result<PathBuf, String> {
    let first = dir.join(desired_name);
    if path_eq(&first, source) {
        return Ok(first);
    }
    if fs::symlink_metadata(&first).is_err() {
        return Ok(first);
    }
    let (stem, ext) = if is_dir { (desired_name, "") } else { split_file_stem_ext(desired_name) };
    for n in 2..10000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if path_eq(&candidate, source) || fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(format!("同名文件过多: {desired_name}"))
}

/// Standardize loose desktop folders/files into `YY-MM-<prefix>-<subject>` and classify them
/// into matching fence zones. Saves an undo snapshot before modifying files.
pub fn organize_desktop(
    cfg: &mut FencesCfg,
    desktop_dir: &Path,
    snapshot_path: &Path,
    ym: &str,
    prefix: &str,
    now_unix: i64,
) -> Result<OrganizeReport, String> {
    if !desktop_dir.is_dir() {
        return Err(format!("桌面目录不存在: {}", desktop_dir.display()));
    }
    let prefix = normalize_prefix(prefix);
    let before_fences = cfg.clone();
    let mut report = OrganizeReport::default();
    let mut moves: Vec<MoveRecord> = Vec::new();
    let mut created_dirs: Vec<PathBuf> = Vec::new();

    let mut entries: Vec<(PathBuf, String, bool)> = fs::read_dir(desktop_dir)
        .map_err(|e| format!("无法读取桌面目录: {e}"))?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_protected_entry(&path, &name, cfg) || already_assigned(&path, cfg) {
                return None;
            }
            let is_dir = fs::symlink_metadata(&path).ok()?.is_dir();
            Some((path, name, is_dir))
        })
        .collect();
    entries.sort_by(|a, b| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()));

    if entries.is_empty() {
        return Ok(report);
    }

    // Save pre-flight snapshot before touching the filesystem.
    let preflight = OrganizeSnapshot {
        created_at: now_unix,
        desktop_root: desktop_dir.to_path_buf(),
        before_fences: before_fences.clone(),
        moves: vec![],
        created_dirs: vec![],
    };
    let pre_bytes = serde_json::to_vec_pretty(&preflight).map_err(|e| e.to_string())?;
    let previous_snapshot = fs::read(snapshot_path).ok();
    store::write_atomic(snapshot_path, &pre_bytes).map_err(|e| format!("保存整理快照失败: {e}"))?;

    cfg.enabled = true;

    for (src, name, is_dir) in entries {
        let zone_idx = match target_zone_for(cfg, desktop_dir, &name, &src, is_dir, ym, &prefix, &mut created_dirs) {
            Ok(idx) => idx,
            Err(reason) => {
                report.skipped.push(OrganizeSkip { path: src, reason });
                continue;
            }
        };
        let desired_name = standardize_name(&name, is_dir, ym, &prefix);
        let dest_dir = cfg.zones[zone_idx].storage_root.clone().unwrap_or_else(|| desktop_dir.to_path_buf());
        if !dest_dir.exists() {
            if let Err(e) = fs::create_dir_all(&dest_dir) {
                report.skipped.push(OrganizeSkip { path: src, reason: format!("无法创建目标目录: {e}") });
                continue;
            }
            created_dirs.push(dest_dir.clone());
        }
        let dst = match unique_destination(&dest_dir, &desired_name, is_dir, &src) {
            Ok(p) => p,
            Err(reason) => {
                report.skipped.push(OrganizeSkip { path: src, reason });
                continue;
            }
        };
        let final_path = if path_eq(&src, &dst) {
            src.clone()
        } else {
            match fs::rename(&src, &dst) {
                Ok(()) => {
                    let moved_dir = !path_eq(src.parent().unwrap_or(desktop_dir), dst.parent().unwrap_or(desktop_dir));
                    if moved_dir {
                        report.moved += 1;
                    } else {
                        report.renamed += 1;
                    }
                    moves.push(MoveRecord { from: src.clone(), to: dst.clone() });
                    dst
                }
                Err(e) => {
                    // Busy/locked file: skip safely and log without aborting the batch.
                    report.skipped.push(OrganizeSkip { path: src, reason: format!("文件被占用或无法移动: {e}") });
                    continue;
                }
            }
        };

        let zone = &mut cfg.zones[zone_idx];
        let in_storage_root = zone.storage_root.as_deref().is_some_and(|root| final_path.parent().is_some_and(|p| path_eq(p, root)));
        if !in_storage_root {
            let s = final_path.to_string_lossy().into_owned();
            if is_dir {
                zone.bind_folder(s);
            } else if !zone.entries.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
                zone.entries.push(s);
            }
        }
        report.classified += 1;
    }

    if moves.is_empty() && created_dirs.is_empty() && *cfg == before_fences {
        // Nothing changed: preserve any previous undo snapshot instead of clobbering it.
        if let Some(prev) = previous_snapshot {
            let _ = store::write_atomic(snapshot_path, &prev);
        } else {
            let _ = fs::remove_file(snapshot_path);
        }
        return Ok(report);
    }

    let final_snap = OrganizeSnapshot {
        created_at: now_unix,
        desktop_root: desktop_dir.to_path_buf(),
        before_fences,
        moves,
        created_dirs,
    };
    let bytes = serde_json::to_vec_pretty(&final_snap).map_err(|e| e.to_string())?;
    store::write_atomic(snapshot_path, &bytes).map_err(|e| format!("更新整理快照失败: {e}"))?;
    report.snapshot_saved = true;
    Ok(report)
}

/// Losslessly revert the most recent `organize_desktop` run from its snapshot.
pub fn undo_organize(cfg: &mut FencesCfg, snapshot_path: &Path) -> Result<UndoReport, String> {
    let bytes = fs::read(snapshot_path).map_err(|_| "没有可撤销的整理记录".to_string())?;
    let snap: OrganizeSnapshot = serde_json::from_slice(&bytes).map_err(|e| format!("整理快照损坏: {e}"))?;
    let mut report = UndoReport::default();

    for rec in snap.moves.iter().rev() {
        if fs::symlink_metadata(&rec.to).is_err() {
            report.skipped.push(OrganizeSkip { path: rec.to.clone(), reason: "目标文件已不存在".into() });
            continue;
        }
        if !path_eq(&rec.from, &rec.to) && fs::symlink_metadata(&rec.from).is_ok() {
            report.skipped.push(OrganizeSkip { path: rec.from.clone(), reason: "原路径已被占用".into() });
            continue;
        }
        if let Some(parent) = rec.from.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::rename(&rec.to, &rec.from) {
            Ok(()) => report.restored += 1,
            Err(e) => report.skipped.push(OrganizeSkip { path: rec.to.clone(), reason: format!("无法还原: {e}") }),
        }
    }

    for dir in snap.created_dirs.iter().rev() {
        // Remove only if completely empty; never recursively delete user data.
        let _ = fs::remove_dir(dir);
    }

    *cfg = snap.before_fences;
    let _ = fs::remove_file(snapshot_path);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("careydesk-org-{tag}-{}", new_zone("t").id));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn standard_prefix_detection_and_idempotency() {
        assert!(has_standard_prefix("26-12-方舟-CareyDesk宣传素材"));
        assert!(has_standard_prefix("26-01-团队-项目A"));
        assert!(!has_standard_prefix("12-10-工作台项目"));
        assert!(!has_standard_prefix("26-13-方舟-非法月份"));
        assert!(!has_standard_prefix("ugly duck"));
        assert_eq!(standardize_name("26-12-方舟-已有项目", true, "26-12", "方舟"), "26-12-方舟-已有项目");
        assert_eq!(standardize_name("26-12-方舟-文档.docx", false, "26-12", "方舟"), "26-12-方舟-文档.docx");
        assert_eq!(standardize_name("  --.Demo.1..-- ", true, "26-12", "方舟"), "26-12-方舟-Demo-1");
        assert_eq!(standardize_name("Setup v2.1.exe", false, "26-12", "方舟"), "26-12-方舟-Setup-v2-1.exe");
        assert_eq!(standardize_name("archive.tar.gz", false, "26-12", "方舟"), "26-12-方舟-archive.tar.gz");
    }

    #[test]
    fn isolated_organize_idempotent_collision_and_lossless_undo() {
        let root = temp_workspace("full");
        let desk = root.join("Desktop");
        let snap = root.join("undo.json");
        fs::create_dir_all(&desk).unwrap();

        // Prepare existing zones matching studio layout.
        let pkg_root = desk.join("26-12-方舟-安装包");
        fs::create_dir_all(&pkg_root).unwrap();
        let mut carey = new_zone("自研产品 · Carey 生态");
        carey.id = "carey".into();
        let mut film = new_zone("IP 与 AI 影视项目");
        film.id = "film".into();
        let mut media = new_zone("新媒体与商务行政");
        media.id = "media".into();
        let mut packages = new_zone("26-12-方舟-安装包");
        packages.id = "packages".into();
        packages.storage_root = Some(pkg_root.clone());

        let mut cfg = FencesCfg { enabled: true, zones: vec![carey, film, media, packages], ..Default::default() };
        let original_cfg = cfg.clone();

        // Create messy loose folders, already-prefixed folder, collision pair, loose installer, loose doc, and protected desktop.ini + .lnk.
        fs::create_dir_all(desk.join("--ugly  duck")).unwrap();
        fs::write(desk.join("--ugly  duck").join("script.txt"), "scene 1").unwrap();
        fs::create_dir_all(desk.join("26-12-方舟-已有漫剧")).unwrap();
        // Collision test: both "CareyTool" and existing "26-12-方舟-CareyTool"
        fs::create_dir_all(desk.join("26-12-方舟-CareyTool")).unwrap();
        fs::create_dir_all(desk.join("CareyTool")).unwrap();
        fs::write(desk.join("CareyTool").join("marker.txt"), "second").unwrap();
        // Installer & loose doc
        fs::write(desk.join("MyAppSetup.exe"), b"MZ").unwrap();
        fs::write(desk.join("洛阳合同.docx"), b"doc").unwrap();
        // Protected special items (desktop.ini, .lnk, dotfile, hidden file)
        fs::write(desk.join("desktop.ini"), "[.ShellClassInfo]").unwrap();
        fs::write(desk.join("Shortcut.lnk"), "lnk").unwrap();
        fs::write(desk.join(".hidden_env"), "secret").unwrap();
        let hidden_file = desk.join("win_hidden.txt");
        fs::write(&hidden_file, "hidden").unwrap();
        #[cfg(windows)]
        unsafe {
            use windows::{core::HSTRING, Win32::Storage::FileSystem::*};
            let _ = SetFileAttributesW(&HSTRING::from(hidden_file.as_os_str()), FILE_ATTRIBUTE_HIDDEN);
        }

        // Pass 1: Organize
        let r1 = organize_desktop(&mut cfg, &desk, &snap, "26-12", "方舟", 1700000000).unwrap();
        assert!(r1.snapshot_saved);
        assert!(snapshot_exists(&snap));
        assert!(r1.skipped.is_empty());
        assert!(r1.classified >= 6);

        // Verify standardized names, collision avoidance, installer move, and protected untouched.
        assert!(desk.join("26-12-方舟-ugly-duck").is_dir());
        assert!(desk.join("26-12-方舟-已有漫剧").is_dir());
        assert!(desk.join("26-12-方舟-CareyTool").is_dir());
        assert!(desk.join("26-12-方舟-CareyTool (2)").is_dir());
        assert_eq!(fs::read_to_string(desk.join("26-12-方舟-CareyTool (2)").join("marker.txt")).unwrap(), "second");
        assert!(pkg_root.join("26-12-方舟-MyAppSetup.exe").is_file());
        assert!(!desk.join("MyAppSetup.exe").exists());
        assert!(desk.join("26-12-方舟-洛阳合同.docx").is_file());
        assert!(desk.join("desktop.ini").is_file());
        assert!(desk.join("Shortcut.lnk").is_file());
        assert!(desk.join(".hidden_env").is_file());
        assert!(hidden_file.is_file());

        // Verify zone classification
        assert!(cfg.zones[0].folder_paths.iter().any(|p| p.ends_with("26-12-方舟-CareyTool")));
        assert!(cfg.zones[0].folder_paths.iter().any(|p| p.ends_with("26-12-方舟-CareyTool (2)")));
        assert!(cfg.zones[1].folder_paths.iter().any(|p| p.ends_with("26-12-方舟-ugly-duck")));
        assert!(cfg.zones[1].folder_paths.iter().any(|p| p.ends_with("26-12-方舟-已有漫剧")));
        assert!(cfg.zones[2].entries.iter().any(|p| p.ends_with("26-12-方舟-洛阳合同.docx")));

        // Pass 2: Strict idempotency (second run must do 0 renames, 0 moves, 0 double prefixes, and keep Pass 1 undo snapshot!)
        let cfg_after_r1 = cfg.clone();
        let r2 = organize_desktop(&mut cfg, &desk, &snap, "26-12", "方舟", 1700000010).unwrap();
        assert_eq!(r2.renamed, 0);
        assert_eq!(r2.moved, 0);
        assert_eq!(r2.classified, 0);
        assert_eq!(cfg, cfg_after_r1);
        assert!(snapshot_exists(&snap));

        // Even if an already-prefixed folder is removed from folder_paths and re-organized, it must NOT double-prefix.
        let mut cfg_recheck = cfg.clone();
        cfg_recheck.zones[1].folder_paths.retain(|p| !p.ends_with("26-12-方舟-已有漫剧"));
        let snap2 = root.join("undo2.json");
        let r_rebind = organize_desktop(&mut cfg_recheck, &desk, &snap2, "26-12", "方舟", 1700000020).unwrap();
        assert_eq!(r_rebind.renamed, 0);
        assert!(desk.join("26-12-方舟-已有漫剧").is_dir());
        assert!(!desk.join("26-12-方舟-26-12-方舟-已有漫剧").exists());

        // Pass 3: Lossless Undo restores exact original names, locations, and FencesCfg!
        let undo = undo_organize(&mut cfg, &snap).unwrap();
        assert!(undo.skipped.is_empty());
        assert!(undo.restored >= 4);
        assert!(!snapshot_exists(&snap));
        assert_eq!(cfg, original_cfg);
        assert!(desk.join("--ugly  duck").join("script.txt").is_file());
        assert!(desk.join("CareyTool").join("marker.txt").is_file());
        assert!(desk.join("26-12-方舟-CareyTool").is_dir());
        assert!(!desk.join("26-12-方舟-CareyTool (2)").exists());
        assert!(desk.join("MyAppSetup.exe").is_file());
        assert!(!pkg_root.join("26-12-方舟-MyAppSetup.exe").exists());
        assert!(desk.join("洛阳合同.docx").is_file());
        assert!(desk.join("desktop.ini").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn busy_file_is_safely_skipped_without_aborting_batch() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = temp_workspace("busy");
        let desk = root.join("Desktop");
        let snap = root.join("undo.json");
        fs::create_dir_all(&desk).unwrap();
        let locked_path = desk.join("locked_report.txt");
        let free_path = desk.join("free_note.txt");
        fs::write(&locked_path, "busy").unwrap();
        fs::write(&free_path, "ok").unwrap();
        // Hold exclusive handle (share_mode = 0) so rename fails with sharing violation.
        let _guard = OpenOptions::new().read(true).write(true).share_mode(0).open(&locked_path).unwrap();
        let mut cfg = FencesCfg::default();
        let report = organize_desktop(&mut cfg, &desk, &snap, "26-12", "方舟", 1700000100).unwrap();
        assert_eq!(report.skipped.len(), 1);
        assert!(path_eq(&report.skipped[0].path, &locked_path));
        assert_eq!(report.renamed, 1);
        assert!(desk.join("26-12-方舟-free_note.txt").is_file());
        assert!(locked_path.is_file());
        drop(_guard);
        let _ = fs::remove_dir_all(&root);
    }
}
