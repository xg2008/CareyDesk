//! Shared user-level maintenance tools for CareyDisk and CareyClean.
mod duplicates;
mod software;
use crate::panel::*;
use duplicates::Group;
use software::{App, Source, Startup};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

enum Page {
    Duplicates(Vec<Group>),
    Apps(Vec<App>),
    Startup(Vec<Startup>),
}
enum Update {
    Progress(String),
    Done(Result<(Vec<Group>, duplicates::Progress), std::io::Error>),
}
struct Tools {
    page: Page,
    visible: Vec<usize>,
    folder: String,
    summary: String,
    worker: Option<(Arc<AtomicBool>, mpsc::Receiver<Update>)>,
}
impl Drop for Tools {
    fn drop(&mut self) {
        if let Some((cancel, _)) = &self.worker {
            cancel.store(true, Relaxed)
        }
    }
}
impl Tools {
    fn refresh(&mut self, ui: &Panel) {
        self.visible.clear();
        let query = ui.input().to_lowercase();
        let mut rows = vec![];
        let mut add = |i: usize, label: &str| {
            if label.to_lowercase().contains(&query) {
                self.visible.push(i);
                rows.push(format!("  {label}"))
            }
        };
        match &self.page {
            Page::Duplicates(groups) => {
                for (i, g) in groups.iter().enumerate() {
                    for (j, p) in g.paths.iter().enumerate() {
                        self.visible.push(i);
                        rows.push(format!(
                            "  第 {} 组    {}    {}    {}",
                            i + 1,
                            if j == 0 { "保留" } else { "副本" },
                            crate::mft::human(g.size),
                            p.display()
                        ));
                    }
                }
                ui.status(&self.summary);
            }
            Page::Apps(apps) => {
                for (i, a) in apps.iter().enumerate() {
                    add(i, &a.label)
                }
                ui.status(&format!(
                    "已安装软件  {} 项    ·    在上方输入名称、版本或发布商筛选",
                    rows.len()
                ));
            }
            Page::Startup(items) => {
                for (i, a) in items.iter().enumerate() {
                    add(i, &a.label)
                }
                ui.status(&format!("开机启动项  {} 项    ·    可筛选用户 Run 和启动文件夹，系统级项目只读", rows.len()));
            }
        }
        ui.rows(rows);
        ui.enable(6, false);
    }
    fn controls(&self, ui: &Panel) {
        ui.page(match self.page { Page::Duplicates(_) => 1, Page::Apps(_) => 2, Page::Startup(_) => 3 });
        let dupes = matches!(self.page, Page::Duplicates(_));
        let idle = self.worker.is_none();
        for i in 1..=3 {
            ui.enable(i, idle)
        }
        ui.enable(INPUT, idle);
        ui.enable(4, dupes && idle);
        ui.text(
            5,
            if !idle {
                "取消扫描"
            } else if dupes {
                "开始扫描"
            } else {
                "刷新列表"
            },
        );
        ui.text(
            6,
            match self.page {
                Page::Duplicates(_) => "回收本组副本",
                Page::Apps(_) => "启动卸载",
                Page::Startup(_) => "禁用 / 恢复",
            },
        );
    }
    fn scan(&mut self, ui: &Panel) {
        self.folder = ui.input();
        if self.folder.is_empty() {
            ui.status("请粘贴或拖入待扫描文件夹");
            return;
        }
        let path = PathBuf::from(&self.folder);
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.worker = Some((cancel.clone(), rx));
        self.page = Page::Duplicates(vec![]);
        self.summary = "正在按大小分组、采样并核对 SHA-256…".into();
        self.controls(ui);
        self.refresh(ui);
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let result = duplicates::scan(&path, &cancel, |stats| {
                if last.elapsed() >= Duration::from_millis(150) {
                    let _ = tx.send(Update::Progress(stats.summary()));
                    last = Instant::now();
                }
            });
            let _ = tx.send(Update::Done(result));
        });
    }
    fn event(&mut self, ui: &Panel, id: usize) {
        if let Some((cancel, rx)) = &self.worker {
            if id == 5 {
                cancel.store(true, Relaxed);
                ui.status("正在取消…")
            }
            if id != TICK {
                return;
            }
            while let Ok(update) = rx.try_recv() {
                match update {
                    Update::Progress(s) => ui.status(&s),
                    Update::Done(result) => {
                        self.worker = None;
                        match result {
                            Ok((groups, stats)) => {
                                self.page = Page::Duplicates(groups);
                                self.summary = stats.summary()
                            }
                            Err(e) => self.summary = e.to_string(),
                        }
                        self.controls(ui);
                        self.refresh(ui);
                        return;
                    }
                }
            }
            return;
        }
        let selected = ui.selected().and_then(|i| self.visible.get(i)).copied();
        match id {
            0..=3 => {
                if matches!(self.page, Page::Duplicates(_)) && id != 0 {
                    self.folder = ui.input()
                }
                self.page = match id {
                    2 => Page::Apps(software::apps()),
                    3 => Page::Startup(software::startup()),
                    _ => {
                        self.summary = "重复文件    粘贴或拖入文件夹后开始扫描。每组按路径排序，始终保留第一份。".into();
                        Page::Duplicates(vec![])
                    }
                };
                ui.text(INPUT, if id < 2 { &self.folder } else { "" });
                self.controls(ui);
                self.refresh(ui);
            }
            4 => {
                if let Some(path) = ui.pick(true) {
                    ui.text(INPUT, &path.to_string_lossy())
                }
            }
            INPUT | DROP => {
                if matches!(self.page, Page::Duplicates(_)) {
                    if ui.input() != self.folder {
                        self.folder = ui.input();
                        self.page = Page::Duplicates(vec![]);
                        self.summary = "点击开始扫描。每组保留第一份。".into();
                        self.refresh(ui)
                    }
                } else {
                    self.refresh(ui)
                }
            }
            5 => {
                match self.page {
                    Page::Duplicates(_) => return self.scan(ui),
                    Page::Apps(_) => self.page = Page::Apps(software::apps()),
                    Page::Startup(_) => self.page = Page::Startup(software::startup()),
                }
                self.refresh(ui)
            }
            LIST => {
                ui.enable(
                    6,
                    selected.is_some_and(|i| match &self.page {
                        Page::Duplicates(_) => true,
                        Page::Apps(v) => !v[i].command.is_empty(),
                        Page::Startup(v) => !matches!(v[i].source, Source::System),
                    }),
                );
            }
            6 => {
                if let Some(i) = selected {
                    match &mut self.page {
                        Page::Duplicates(groups) => {
                            if self.folder != ui.input() {
                                return;
                            }
                            let g = &groups[i];
                            let names =
                                g.paths.iter().skip(1).take(6).map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
                            if !ui.confirm(&format!("将第 {} 组的 {} 份副本移入回收站，共 {}。\n保留文件\n{}\n\n待回收{}：\n{}\n\n如果系统提示永久删除，请取消。",i+1,g.paths.len()-1,crate::mft::human(g.reclaim()),g.paths[0].display(),if g.paths.len()>7{"（前 6 项）"}else{""},names)){return}
                            self.summary = match duplicates::recycle(g) {
                                Ok(()) => "已提交回收，保留文件未改动。清空回收站后释放磁盘空间。".into(),
                                Err(e) => format!("未完成回收，请重新扫描。{e}"),
                            };
                            groups.remove(i);
                            self.refresh(ui)
                        }
                        Page::Apps(v) => {
                            let app = &v[i];
                            if ui.confirm(&format!("启动原厂卸载程序？\n{}\n\n{}", app.label, app.command)) {
                                match software::launch(&app.command) {
                                    Ok(()) => ui.status("已启动卸载程序，完成后可刷新列表"),
                                    Err(e) => ui.status(&e.to_string()),
                                }
                            }
                        }
                        Page::Startup(v) => {
                            let item = &v[i];
                            if ui.confirm(&format!(
                                "{}此启动项？\n{}",
                                if item.disabled { "恢复" } else { "备份并禁用" },
                                item.label
                            )) {
                                match item.toggle() {
                                    Ok(()) => {
                                        *v = software::startup();
                                        self.refresh(ui)
                                    }
                                    Err(e) => ui.status(&e.to_string()),
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
pub fn run(folder: String) {
    let mut tools = Tools { page: Page::Duplicates(vec![]), visible: vec![], folder, summary: String::new(), worker: None };
    crate::panel::run(
        "CareyClean   ·   磁盘维护",
        &["重复文件", "软件卸载", "开机启动项", "选择文件夹", "开始扫描", "回收本组副本"],
        |ui, id| tools.event(ui, id),
    );
}
