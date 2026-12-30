//! The same geometry drives drawing, pointer clicks and OLE drops.
use crate::{
    app::{App, Tick},
    jobs::Msg,
    overlay::Slot,
    pick::Purpose,
    state::*,
    ui::*,
    views::topic,
};
use smooth_core::{
    config::OutputMode,
    converter::{available_targets, convert_file, images_to_pdf, ConvertTarget as Format},
    rect,
};
use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
    time::Instant,
};

pub const SIZE: (f32, f32) = (356.0, 396.0);
const CENTER: (f32, f32) = (178.0, 205.0);
const R: f32 = 119.0;
const BAND: f32 = 72.0;
const GAP: f32 = 0.053;

#[derive(Default)]
pub struct Ring {
    pub files: Vec<String>,
    pub hover: Option<Target>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Image(Format),
    Text,
    Html,
}

impl Target {
    fn extension(self) -> &'static str {
        match self {
            Self::Image(f) => f.extension(),
            Self::Text => "txt",
            Self::Html => "html",
        }
    }
}

fn documents(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|p| Path::new(p).extension().and_then(|s| s.to_str()).is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "docx" | "xlsx" | "pptx" | "pdf")))
}

pub fn supported(files: &[String]) -> bool {
    documents(files) || images(files)
}

fn images(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|p| !available_targets(Path::new(p)).is_empty())
}

impl Ring {
    fn targets(&self) -> Vec<Target> {
        if documents(&self.files) {
            return vec![Target::Text, Target::Html];
        }
        if self.files.is_empty() {
            return Format::ALL.map(Target::Image).to_vec();
        }
        // Mixed selections can include an already converted file. Never re-encode it.
        let mut enabled = Vec::new();
        for path in &self.files {
            for target in available_targets(Path::new(path)) {
                if !enabled.contains(&target) {
                    enabled.push(target);
                }
            }
            if enabled.len() == Format::ALL.len() {
                break;
            }
        }
        Format::ALL.into_iter().filter(|f| enabled.contains(f)).map(Target::Image).collect()
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Target> {
        let (x, y) = (x - CENTER.0, y - CENTER.1);
        if (x.hypot(y) - R).abs() > BAND / 2.0 {
            return None;
        }
        let targets = self.targets();
        if targets.is_empty() {
            return None;
        }
        let n = targets.len() as f32;
        let turn = (x.atan2(-y) / TAU).rem_euclid(1.0);
        let sector = (turn * n).round();
        // The compositor draws round arc caps. Empty pixels between caps are not targets.
        let beyond = ((turn - sector / n).abs() - (0.5 / n - GAP)).max(0.0);
        let (sin, cos) = (TAU * beyond).sin_cos();
        if (x.hypot(y) - R * cos).hypot(R * sin) > BAND / 2.0 {
            return None;
        }
        targets.get(sector as usize % targets.len()).copied()
    }
}

pub fn draw(ui: &mut Ui) {
    let (c, ring) = (ui.c, &ui.st.ring);
    let (cx, cy) = CENTER;
    let docs = documents(&ring.files);
    ui.text(if docs { "文档转换 · 仅提取文字" } else { "离线格式转换" }, rect(20.0, 10.0, 270.0, 26.0), 15.0, 600, c.text);
    ui.icon_button(rect(310.0, 7.0, 32.0, 32.0), g::CLOSE, "关闭", Act::Close);
    let targets = ring.targets();
    let n = targets.len() as f32;
    for (i, &target) in targets.iter().enumerate() {
        let merge = target == Target::Image(Format::Pdf) && ring.files.len() > 1;
        let turn = i as f32 / n;
        let (sin, cos) = (turn * TAU).sin_cos();
        let (x, y) = (cx + R * sin, cy - R * cos);
        let highlight = Some(target) == ring.hover || merge && ring.hover.is_none();
        let (bg, fg) = if highlight { (c.accent, c.on_accent) } else { (c.track, c.text) };
        let half = 0.5 / n - GAP;
        ui.p.arc(cx, cy, R, BAND, turn - half, turn + half, bg);
        let mut name = target.extension().to_uppercase();
        if target == Target::Image(Format::WebP) {
            name = "WebP".into();
        }
        if merge {
            ui.center("合并为", rect(x - 34.0, y - 18.0, 68.0, 16.0), 11.0, 500, fg);
        }
        let r = rect(x - 34.0, y - 13.0, 68.0, 26.0);
        ui.center(&name, r.offset(0.0, if merge { 8.0 } else { 0.0 }), 14.0, 650, fg);
        let act = if ring.files.is_empty() { Act::Browse(Purpose::ConvertFiles) } else { Act::Convert(target) };
        ui.spot(r.inset(0.0, -8.0), if merge { "合并为 PDF" } else { &name }, 18.0, act);
    }
    let mid = rect(cx - 71.0, cy - 70.0, 142.0, 140.0);
    ui.p.icon(g::PICTURE, rect(cx - 16.0, cy - 44.0, 32.0, 32.0), 26.0, c.accent);
    let title = if ring.files.is_empty() {
        "选择图片或文档".into()
    } else if docs {
        format!("{} 份文档", ring.files.len())
    } else {
        format!("{} 张图片", ring.files.len())
    };
    ui.center(&title, rect(cx - 70.0, cy - 4.0, 140.0, 24.0), 15.0, 600, c.text);
    ui.center(if ring.files.is_empty() { "或拖到这里" } else { "点击重新选择" }, rect(cx - 70.0, cy + 20.0, 140.0, 20.0), 12.0, 400, c.dim);
    ui.spot(mid, "选择图片或文档", 70.0, Act::Browse(Purpose::ConvertFiles));
    let dest = ui.st.cfg.converter.output_mode.output_dir().map(|p| p.display().to_string()).unwrap_or_else(|| "原文件所在目录".into());
    ui.center(&format!("保存到  {dest}"), rect(18.0, 366.0, 320.0, 22.0), 11.5, 400, c.dim);
}

impl App {
    pub fn selected_paths(&mut self, purpose: Purpose, paths: Vec<String>) {
        let first = paths.first().cloned();
        let page = match purpose {
            Purpose::Wallpaper(_) => return,
            Purpose::Music => {
                if let Some(path) = first {
                    self.set(|c| crate::app_picker::choose(c, path));
                }
                return;
            }
            Purpose::ConvertFiles => {
                if supported(&paths) {
                    self.st.ring = Ring { files: paths, hover: None };
                } else if !paths.is_empty() {
                    self.say("请分别选择图片或文档", "文档支持 DOCX、XLSX、PPTX 和 PDF");
                    return;
                }
                self.open(What::Convert, None, None);
                return;
            }
            Purpose::Output => {
                if let Some(path) = first {
                    self.set(|c| c.converter.output_mode = OutputMode::Directory(path));
                }
                Page::Tools
            }
            Purpose::Documents => {
                if let Some(path) = first {
                    self.set(|c| {
                        if !c.search.doc_search_roots.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                            c.search.doc_search_roots.push(path);
                        }
                    });
                }
                Page::Search
            }
            Purpose::SyncFolder => {
                self.open(What::Settings(Page::Sync), None, None);
                self.st.sync.choosing_folder = false;
                if let Some(path) = first {
                    self.st.sync.draft.folder = path.into();
                }
                return;
            }
            Purpose::Profile(export) => {
                if let Some(path) = first {
                    self.profile_file(export, &path);
                }
                return;
            }
            Purpose::DefaultRoot => {
                if let Some(path) = first {
                    self.set(|c| c.fences.default_project_fence_root = Some(path.into()));
                }
                Page::Widgets
            }
            Purpose::MoveRoot(id, migrate) => {
                if let Some(path) = first {
                    self.move_project(&id, path.into(), migrate);
                }
                return;
            }
            Purpose::Fence(id) => {
                if let Some(path) = first {
                    self.set(|c| {
                        if let Some(z) = c.fences.zones.iter_mut().find(|z| z.id == id) {
                            z.folder_path = Some(path);
                        }
                    });
                }
                return;
            }
        };
        self.open(What::Settings(page), None, None);
    }

    pub fn convert(&mut self, target: Target) {
        if !self.st.cfg.converter.ring_enabled || !self.st.ring.targets().contains(&target) || self.st.ring.files.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = std::mem::take(&mut self.st.ring).files.into_iter().map(PathBuf::from).collect();
        let mode = self.st.cfg.converter.output_mode.clone();
        let link = self.link.clone();
        self.close(false);
        self.say("正在转换", &format!("共 {} 个文件", paths.len()));
        if let Err(e) = std::thread::Builder::new().name("image-convert".into()).spawn(move || {
            let start = Instant::now();
            let dest = mode.output_dir();
            let outputs = if paths.len() > 1 && target == Target::Image(Format::Pdf) {
                vec![images_to_pdf(&paths, dest)]
            } else if let Target::Image(format) = target {
                paths.iter().filter(|p| available_targets(p).contains(&format)).map(|p| convert_file(p, format, dest)).collect()
            } else {
                paths.iter().map(|p| smooth_core::doc_search::export_text(p, target == Target::Html, dest)).collect()
            };
            let done = outputs.iter().flatten().count();
            let failed = outputs.len() - done;
            let Some(first) = outputs.iter().flatten().next() else {
                let reason = outputs.iter().find_map(|r| r.as_ref().err()).map(ToString::to_string).unwrap_or_default();
                return link.send(Msg::Converted("转换失败".into(), reason, None));
            };
            let name = first.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let mut body = format!("{} ms · 已生成 {done} 个文件", start.elapsed().as_millis());
            if failed > 0 {
                body.push_str(&format!(" · 失败 {failed}"));
            }
            link.send(Msg::Converted(name, body, Some(first.path.to_string_lossy().into_owned())));
        }) {
            self.say("无法启动转换", &e.to_string());
        }
    }

    // A drag can cross from a desktop target into the overlay. Keep its position in screen DIPs.
    pub fn ring_drag(&mut self, h: isize, point: (i32, i32), drop: bool) -> bool {
        if !self.st.cfg.converter.ring_enabled || self.drag_inputs.is_empty() {
            return false;
        }
        let (monitor, x, y, trigger) = if let Some(screen) = self.screens.iter().find(|s| s.input == h) {
            let (x, y) = screen.point(point.0, point.1);
            let trigger = match screen.hit(&self.st, x, y) {
                Some((slot @ Slot::Bar(_), _)) => screen.surface(slot).is_some_and(|s| matches!(s.what, What::Island(_))),
                Some((Slot::TopIsland | Slot::TopBar, _)) => true,
                _ => false,
            };
            (screen.m.id, x, y, trigger)
        } else if let Some((monitor, x, y)) = self.widgets.convert_trigger(h, point, &self.screens) {
            (monitor, x, y, true)
        } else {
            return false;
        };
        let surface = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.surface(Slot::Sheet)).filter(|s| s.what == What::Convert);
        let local = surface.and_then(|s| s.local(x, y));
        if !trigger && local.is_none() {
            return false;
        }
        self.cancel(Tick::Unhover);
        if self.st.ring.files != self.drag_inputs {
            self.st.ring.files.clone_from(&self.drag_inputs);
            self.dirty |= topic::VIEW;
        }
        let hit = local.and_then(|(x, y)| self.st.ring.hit(x, y));
        if self.st.ring.hover != hit {
            self.st.ring.hover = hit;
            self.dirty |= topic::VIEW;
        }
        if drop {
            self.st.ring.hover = None;
            if let Some(target) = hit {
                self.convert(target);
            } else {
                self.open(What::Convert, Some(monitor), None);
            }
        } else if self.shown.panel.as_ref().is_none_or(|p| p.what != What::Convert || p.monitor != monitor) {
            self.open_soft(What::Convert, monitor, rect(x, y, 1.0, 1.0));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_drop_uses_only_text_exports() {
        for path in ["slides.PPTX", "table.xlsx", "letter.docx", "paper.pdf"] {
            let ring = Ring { files: vec![path.into()], hover: None };
            assert!(supported(&ring.files));
            assert_eq!(ring.hit(CENTER.0, CENTER.1 - R), Some(Target::Text));
            assert_eq!(ring.hit(CENTER.0, CENTER.1 + R), Some(Target::Html));
        }
        assert!(!supported(&["paper.pdf".into(), "photo.jpg".into()]));
    }

    #[test]
    fn sector_centers_and_dead_zones() {
        for files in [vec!["a.jpg".into()], vec!["a.bmp".into(), "b.png".into()]] {
            let ring = Ring { files, hover: None };
            let targets = ring.targets();
            for (i, &f) in targets.iter().enumerate() {
                let (s, c) = (TAU * i as f32 / targets.len() as f32).sin_cos();
                assert_eq!(ring.hit(CENTER.0 + s * R, CENTER.1 - c * R), Some(f));
            }
            let (s, c) = (TAU * 0.5 / targets.len() as f32).sin_cos();
            assert_eq!(ring.hit(CENTER.0 + s * R, CENTER.1 - c * R), None);
            assert_eq!(ring.hit(CENTER.0, CENTER.1), None);
            assert_eq!(ring.hit(0.0, 0.0), None);
        }
        assert!(!images(&["bad.txt".into()]));
    }
}
