//! The panels that open above the smaller islands.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Count, Island, Seat};
use smooth_core::date::{span, Date, DAY};
use smooth_core::i18n::{capital, plural, tr, weekday, weekday_short};
use smooth_core::usage::{seats, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd, Player};
use smooth_platform::wins::Win;

const PAD: f32 = 18.0;
const TOP: usize = 6;
const TRANSPORT: f32 = 44.0;
/// One window among those of an app.
pub const PREVIEW: (f32, f32) = (230.0, 170.0);

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    let shortcuts = if st.cfg.tools.enable_task_manager || st.cfg.tools.enable_disk_tools { 42.0 } else { 0.0 };
    match w {
        What::Weather => (400.0, 376.0f32),
        What::Windows(id) => {
            let n = st.windows_on(id, ctx.monitor).len().max(1);
            let cols = n.min(preview_columns(ctx));
            let keys = if preview_player(st, id).is_some() { TRANSPORT } else { 0.0 };
            (cols as f32 * 236.0 + 20.0, n.div_ceil(cols) as f32 * 176.0 + 20.0 + keys)
        }
        What::Widget(i) => match i {
            Island::Memory | Island::Cpu => (340.0, (PAD * 2.0 + 30.0 + 92.0 + 34.0 + TOP as f32 * 38.0 + shortcuts)),
            Island::Network => (340.0, (PAD * 2.0 + 30.0 + 150.0 + 66.0)),
            Island::Disk => (330.0, (PAD * 2.0 + 34.0 + st.stats.disks.len().max(1) as f32 * 72.0 + 40.0 + shortcuts)),
            // Allow AI Usage card to grow up to full screen height above bar so all accounts fit on ONE page!
            Island::Ai => (420.0, (PAD * 2.0 + 34.0 + if plans(st).next().is_none() { 210.0 } else { plans_height(st) + 8.0 })),
            Island::Github => (400.0, 260.0f32),
            Island::ScreenTime => (350.0, (PAD * 2.0 + 40.0 + 60.0 + 118.0 + 8.0 + 6.0 * 38.0)),
            Island::Wallpaper => (440.0, 560.0f32),
            Island::DeskFolders => {
                let body = if st.ai_projects.is_empty() { (st.ai_folders.len() as f32 * 52.0).max(130.0) } else { st.ai_projects.iter().map(|p| 42.0 + p.threads.len().max(1) as f32 * 23.0).sum() };
                (520.0, PAD * 2.0 + 34.0 + body + 42.0)
            }
            // Native "问候语" CareyDock + 分工工作台 + MediaDock Hub panel (auto-fills up to full screen height!)
            Island::DeskWork => {
                let task_h = st.hub.tasks.len().max(1) as f32 * 56.0;
                let art_h = st.hub.articles.len().max(1) as f32 * 44.0;
                let h = PAD * 2.0 + 44.0 + 68.0 + 34.0 + task_h + 18.0 + 34.0 + 40.0 + art_h + 44.0;
                (560.0, h.max(420.0))
            }
            Island::DeskAi => (420.0, (PAD * 2.0 + 36.0 + 3.0 * 74.0 + 16.0)),
            Island::DeskIme => (340.0, 232.0),
            Island::Apps => {
                let n = super::bar::tasks(st, ctx.monitor).len().saturating_sub(ctx.apps).max(1);
                (n.min(5) as f32 * 84.0 + 24.0, (n.div_ceil(5) as f32 * 86.0 + 24.0))
            }
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    let mut h = a.cut_top(26.0);
    a.cut_top(6.0);
    ui.icon_button(h.cut_right(26.0).center(24.0, 24.0), g::CLOSE, tr("Close"), Act::Close);
    if !right.is_empty() {
        h.cut_right(6.0);
        let w = ui.p.measure(right, 12.5, 400) + 4.0;
        ui.right(right, h.cut_right(w), 12.5, 400, ui.c.dim);
    }
    ui.text(s, h, 15.0, 600, ui.c.text);
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let i = match w {
        What::Weather => return weather(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, ui.p.area(), false, None);
            }
            return;
        }
        What::Widget(i) => *i,
        _ => return,
    };
    if matches!(i, Island::Cpu | Island::Memory | Island::Disk) {
        let mut links = vec![];
        if st.cfg.tools.enable_task_manager { links.push((g::SPEED, tr("Task Manager"), Act::TaskManager)); }
        if st.cfg.tools.enable_disk_tools { links.push((g::DISK, tr("Disk usage"), Act::DiskAnalyzer)); }
        if !links.is_empty() {
            let foot = a.cut_bottom(42.0).cut_bottom(34.0);
            for (r, (icon, label, act)) in foot.columns(links.len(), 8.0).into_iter().zip(links) {
                ui.button(r, Some(icon), label, Kind::Normal, act);
            }
        }
    }
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            title(ui, &mut a, tr("Memory"), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
            big(ui, &mut a, v, tr("in use"));
            top(ui, a, true);
        }
        Island::Cpu => {
            title(ui, &mut a, tr("Processor"), "");
            let mut r = a.cut_top(80.0);
            a.cut_top(12.0);
            ui.card(r);
            r = r.inset(14.0, 12.0);
            ui.text(&percent(st.stats.cpu), r.cut_left(86.0), 26.0, 600, c.text);
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, load_color(&c, st.stats.cpu), true);
            top(ui, a, false);
        }
        Island::Network => {
            title(ui, &mut a, tr("Network"), if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name });
            let r = a.cut_top(138.0);
            a.cut_top(12.0);
            ui.card(r);
            let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
            for (k, col) in [(0, c.accent), (1, c.good)] {
                let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
                while h.len() < 60 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(r.inset(12.0, 16.0), &h, 2.0, col, k == 0);
            }
            ui.right(&speed(peak as f64), rect(r.x, r.y + 5.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
            for (r, (l, v, col)) in a.columns(2, 10.0).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.card(r);
                ui.p.circle(r.x + 17.0, r.y + 21.0, 4.0, col);
                ui.text(l, rect(r.x + 28.0, r.y + 11.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
                ui.text(&speed(v), rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
            }
        }
        Island::Disk => {
            title(ui, &mut a, tr("Disks"), "");
            a.cut_top(4.0);
            for d in &st.stats.disks {
                if a.h < 112.0 { break; }
                let r = a.cut_top(72.0).inset(0.0, 4.0);
                ui.card(r);
                let mut q = r.inset(14.0, 11.0);
                let name = if d.label.is_empty() { format!("{} {}:", tr("Disk"), d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                let mut t = q.cut_top(20.0);
                ui.right(&format!("{} {} · {} {}", percent(d.busy), tr("active"), bytes(d.free), tr("free")), t.cut_right(180.0), 12.0, 400, c.dim);
                ui.text(&name, t, 13.0, 600, c.text);
                let b = rect(q.x, q.bottom() - 10.0, q.w, 7.0);
                let v = 1.0 - d.free as f32 / d.total.max(1) as f32;
                ui.p.fill(b, 3.5, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(7.0), b.h), 3.5, load_color(&c, v));
                ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", d.letter)));
            }
            a.cut_top(6.0);
            if st.cfg.tools.enable_disk_tools {
                ui.button(a.cut_top(34.0), None, tr("Disk maintenance"), Kind::Normal, Act::DiskCleaner);
            } else {
                ui.button(a.cut_top(34.0), None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
            }
        }
        Island::Ai => limits(ui, a),
        Island::Github => github(ui, a),
        Island::ScreenTime => screen(ui, a),
        Island::Wallpaper => {
            title(ui, &mut a, tr("Wallpaper"), "");
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(10.0);
            ui.button(foot, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
            ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * 88.0));
        }
        Island::DeskFolders => {
            title(ui, &mut a, "AI 项目与对话直达", &format!("{} 个项目 · {} 目录", st.ai_projects.len(), st.ai_folders.len()));
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(8.0);
            ui.button(foot, Some('\u{E72C}'), "刷新 AI 项目与非 C 盘目录", Kind::Normal, Act::RefreshFolders);
            if !st.ai_projects.is_empty() {
                let t3_id = st.t3().map(|a| a.id.clone()).unwrap_or_default();
                for p in &st.ai_projects {
                    let lines = p.threads.len().max(1);
                    let card_h = 34.0 + lines as f32 * 23.0 + 8.0;
                    let r = a.cut_top(card_h.min(a.h)).inset(0.0, 3.0);
                    ui.card(r);
                    let mut q = r.inset(11.0, 7.0);
                    let mut hdr = q.cut_top(22.0);
                    if !t3_id.is_empty() {
                        ui.picture(&IconRef::App(t3_id.clone()), hdr.cut_left(20.0).center(18.0, 18.0));
                        hdr.cut_left(6.0);
                    }
                    if !p.folder.is_empty() {
                        let fbtn = hdr.cut_right(54.0).center(50.0, 20.0);
                        ui.p.fill(fbtn, 5.0, c.track);
                        ui.center("📁 打开", fbtn, 10.5, 500, c.text);
                        ui.spot(fbtn, "打开项目文件夹", 5.0, Act::Url(p.folder.clone()));
                        hdr.cut_right(6.0);
                    }
                    ui.text(&p.title, hdr, 13.0, 600, c.text);
                    q.cut_top(3.0);
                    for th in &p.threads {
                        let tr_r = q.cut_top(22.0);
                        ui.spot(tr_r, &th.title, 5.0, Act::Url(th.link.clone()));
                        ui.text(&format!("•  {}", th.title), tr_r.inset(6.0, 0.0), 11.5, 400, c.dim);
                    }
                }
            } else if !st.ai_folders.is_empty() {
                for f in &st.ai_folders {
                    if a.h < 50.0 {
                        break;
                    }
                    let r = a.cut_top(52.0).inset(0.0, 3.0);
                    ui.card(r);
                    let mut q = r.inset(12.0, 7.0);
                    let copy_r = q.cut_right(46.0).center(42.0, 24.0);
                    ui.p.fill(copy_r, 5.0, c.track);
                    ui.center("复制", copy_r, 11.0, 500, c.dim);
                    ui.spot(copy_r, "复制路径", 5.0, Act::Copy(f.path.clone()));
                    let main_r = rect(r.x, r.y, copy_r.x - r.x - 4.0, r.h);
                    ui.spot(main_r, &f.name, 8.0, Act::Url(f.path.clone()));
                    ui.text(&format!("[{}] {}", f.drive, f.name), q.cut_top(19.0), 13.0, 600, c.text);
                    ui.text(&f.path, q, 11.0, 400, c.dim);
                }
            } else {
                ui.empty(a, '\u{E8B7}', "暂未发现 AI 项目或目录", "打开 T3 Code 或在 D/G 盘创建 AI 项目后点击刷新");
            }
        }
        Island::DeskWork => {
            // Header: Greeting + live CareyDock sync badge + Refresh + Settings + Close
            let mut hdr = a.cut_top(34.0);
            ui.icon_button(hdr.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
            hdr.cut_right(4.0);
            ui.icon_button(hdr.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, "设置与分类管理", Act::Open(What::Settings(Page::Groups)));
            hdr.cut_right(4.0);
            ui.icon_button(hdr.cut_right(30.0).center(28.0, 28.0), g::RESTART, "立即刷新工作台数据", Act::RefreshHub);
            hdr.cut_right(8.0);
            let badge = if st.hub.online {
                format!("● 已同步 {}", if st.hub.date.is_empty() { "今日" } else { &st.hub.date })
            } else {
                "○ 等待 CareyDock (4399)".into()
            };
            let bw = ui.p.measure(&badge, 11.5, 500) + 8.0;
            ui.right(&badge, hdr.cut_right(bw), 11.5, 500, if st.hub.online { c.good } else { c.dim });
            ui.text(&greeting(st), hdr, 16.5, 600, c.text);
            a.cut_top(8.0);

            // Top Banner: CareyDock 总控面板 (merged from bar -> clicks jump into T3 + CareyDock Hub!)
            let hero = a.cut_top(60.0);
            ui.card(hero);
            ui.p.stroke(hero, 8.0, 1.0, c.accent.alpha(0.45));
            let mut hq = hero.inset(12.0, 9.0);
            let pic = hq.cut_left(38.0).center(34.0, 34.0);
            if let Some(bmp) = st.icon(crate::careydesk::ICON_CROWN) {
                ui.p.image_fit(&bmp, pic, 1.0);
            }
            hq.cut_left(10.0);
            let open_btn = hq.cut_right(112.0).center(108.0, 30.0);
            ui.button(open_btn, None, "打开 T3 总控", Kind::Primary, Act::OpenCareyDockInT3);
            hq.cut_right(8.0);
            ui.text("CareyDock 总控面板", hq.cut_top(21.0), 14.0, 600, c.text);
            ui.text("点击直达 T3 并打开 CareyDock 调度总控", hq, 11.5, 400, c.dim);
            let hero_click = rect(hero.x, hero.y, open_btn.x - hero.x - 4.0, hero.h);
            ui.spot(hero_click, "打开 CareyDock 总控面板", 8.0, Act::OpenCareyDockInT3);
            a.cut_top(10.0);

            // Scrollable body containing Section 1 (今日分工工作台) + Section 2 (MediaDock 新媒体运营工作台)
            let total_h = desk_work_body_height(st);
            ui.out.body = Some((a, total_h));
        }
        Island::DeskAi => {
            title(ui, &mut a, "CareyDock 工作台直达", "已整合至「问候语」面板");
            a.cut_top(6.0);
            ui.button(a.cut_top(36.0), None, "打开 CareyDock 总控面板", Kind::Primary, Act::OpenCareyDockInT3);
        }
        Island::DeskIme => {
            title(ui, &mut a, "输入法状态与切换", &st.ime.lang);
            a.cut_top(6.0);
            let row1 = a.cut_top(54.0).columns(2, 8.0);
            let row2 = a.cut_top(54.0).columns(2, 8.0);
            let cells = [
                (row1[0], "中 / 英文", if st.ime.chinese { "中文" } else { "英文 (EN)" }, st.ime.chinese, c.accent, Act::ImeToggleCnEn),
                (row1[1], "全 / 半角", if st.ime.full_shape { "全角 ●" } else { "半角 ◐" }, st.ime.full_shape, c.accent, Act::ImeToggleShape),
                (row2[0], "标点符号", if st.ime.cn_punct { "中文 ，。" } else { "英文 ,." }, st.ime.cn_punct, c.good, Act::ImeTogglePunct),
                (row2[1], "大写锁定", if st.ime.caps_lock { "CAPS 开启" } else { "Caps 关闭" }, st.ime.caps_lock, c.warn, Act::ImeToggleCaps),
            ];
            for (box_r, lbl, val, on, col, act) in cells {
                let r = box_r.inset(0.0, 3.0);
                ui.card(r);
                if on {
                    ui.p.stroke(r, 8.0, 1.2, col);
                }
                let mut q = r.inset(10.0, 6.0);
                ui.text(lbl, q.cut_top(16.0), 10.5, 400, c.dim);
                ui.text(val, q, 13.0, 600, if on { col } else { c.text });
                ui.spot(r, lbl, 8.0, act);
            }
            a.cut_top(8.0);
            let btns = a.cut_top(34.0).columns(2, 8.0);
            ui.button(btns[0], None, "切换输入法", Kind::Normal, Act::ImeSwitchLayout);
            ui.button(btns[1], None, "系统语言设置", Kind::Normal, Act::Url("ms-settings:regionlanguage".into()));
        }
        Island::Apps => {
            let tasks = super::bar::tasks(st, ui.ctx.monitor);
            let rest = &tasks[ui.ctx.apps.min(tasks.len())..];
            for (n, t) in rest.iter().enumerate() {
                let r = rect(12.0 + (n % 5) as f32 * 84.0, 12.0 + (n / 5) as f32 * 86.0, 84.0, 86.0).inset(2.0, 2.0);
                let name = st.app_name(&t.id);
                let s = ui.spot(r, &name, 14.0, Act::App(t.id.clone()));
                s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
                let icon = rect(r.cx() - 18.0, r.y + 12.0, 36.0, 36.0);
                if st.cfg.bar.icon_style == smooth_core::config::IconStyle::Jelly3D {
                    let key = st.icon_key(&t.id);
                    crate::jelly::Tile::app(ui, key, &name, icon.w, st.badge(&t.id)).draw(ui.p, icon.inset(-5., -5.), false);
                } else {
                    ui.picture(&IconRef::App(t.id.clone()), icon);
                }
                ui.center(&name, rect(r.x + 4.0, r.bottom() - 26.0, r.w - 8.0, 18.0), 11.5, 400, c.text);
                if !t.windows.is_empty() {
                    let col = if st.alert(t) { c.warn } else { c.accent };
                    ui.p.fill(rect(r.cx() - 3.0, r.y + 51.0, 6.0, 3.0), 1.5, col);
                }
            }
        }
        _ => {}
    }
}

fn big(ui: &mut Ui, a: &mut Rect, v: f32, what: &str) {
    let c = ui.c;
    let r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    let mut q = r.inset(16.0, 0.0);
    let ring = q.cut_left(56.0);
    ui.p.ring(ring.cx(), ring.cy(), 24.0, 6.0, v, load_color(&c, v), c.track);
    q.cut_left(16.0);
    ui.text(&percent(v), rect(q.x, q.cy() - 25.0, q.w, 32.0), 26.0, 600, c.text);
    ui.text(what, rect(q.x, q.cy() + 7.0, q.w, 18.0), 12.5, 400, c.dim);
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    let s = if p < 9.95 { format!("{p:.1}%") } else { format!("{p:.0}%") };
    if smooth_core::i18n::polish() {
        s.replace('.', ",")
    } else {
        s
    }
}
fn top(ui: &mut Ui, mut a: Rect, memory: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.text(if memory { tr("Takes the most memory") } else { tr("Works the hardest") }, a.cut_top(28.0), 12.5, 600, c.dim);
    a.cut_top(6.0);
    for p in st.top.iter().take(TOP) {
        if a.h < 38.0 { break; }
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&if memory { bytes(p.memory) } else { share(p.cpu) }, r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&p.exe), r, 13.0, 400, c.text);
    }
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let mut h = a.cut_top(64.0);
    ui.icon_button(rect(h.right() - 26.0, h.y - 4.0, 28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
    h.cut_right(30.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(60.0), Ui::style(42.0, 400, c.text, smooth_compose::Align::Left));
    h.cut_left(8.0);
    ui.text(&degrees(st, w.temp), h.cut_left(84.0), 38.0, 600, c.text);
    ui.right(town, rect(h.x, h.y + 10.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 32.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let row = a.cut_top(24.0).columns(3, 4.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), format!("{:.0} km/h", w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
        let lw = ui.p.measure(l, 12.0, 400) + 5.0;
        ui.text(l, r, 12.0, 400, c.faint);
        ui.text(&v, rect(r.x + lw, r.y, r.w - lw, r.h), 12.0, 600, c.dim);
    }
    a.cut_top(10.0);
    let hours = a.cut_top(92.0);
    ui.card(hours);
    for (r, (h, t, s, rain)) in hours.inset(8.0, 8.0).columns(7, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), 10.8, 400, c.faint);
        ui.p.text(sky_glyph(*s, (6..21).contains(h)), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, smooth_compose::Align::Center));
        ui.center(&degrees(st, *t), rect(r.x, r.y + 43.0, r.w, 18.0), 13.0, 600, c.text);
        ui.center(&if *rain >= 10.0 { format!("{rain:.0}%") } else { String::new() }, rect(r.x, r.y + 61.0, r.w, 14.0), 10.5, 400, c.accent);
    }
    a.cut_top(10.0);
    let (lo, hi) = w.days.iter().take(5).fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (d, l, h, s)) in w.days.iter().take(5).enumerate() {
        let mut r = a.cut_top(27.0);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.weekday())) };
        ui.text(&name, r.cut_left(108.0), 13.0, 400, c.text);
        ui.p.text(sky_glyph(*s, true), r.cut_left(34.0), Ui::style(15.0, 400, c.text, smooth_compose::Align::Center));
        ui.right(&degrees(st, *l), r.cut_left(38.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, *h), r.cut_right(36.0), 12.5, 600, c.text);
        let b = rect(r.x + 10.0, r.cy() - 2.5, r.w - 14.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (l - lo) / k, b.y, (b.w * (h - l) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}
fn sky_name(s: smooth_core::feeds::Sky) -> &'static str {
    use smooth_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    st.accounts.iter().zip(seats(&st.cfg.ai, &st.accounts)).filter(|x| x.1 != Seat::Hidden).map(|x| x.0)
}
const HEAD: f32 = 30.0;
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| format!("{}: {} {}", window_name(w), tr("at this pace runs out in"), span(s)))
}
fn plan_height(p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8;
    26.0 + HEAD + p.windows.len() as f32 * LIMIT + lines as f32 * LINE + 10.0
}
fn plans_height(st: &State) -> f32 {
    plans(st).map(|p| plan_height(p, utc(st))).sum()
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let gear = rect(a.right() - 58.0, a.y - 2.0, 28.0, 28.0);
    let what = if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") };
    let w = ui.p.measure(tr("AI limits"), 15.0, 600) + 9.0;
    ui.text(what, rect(a.x + w, a.y + 1.0, a.w - w - 62.0, 24.0), 12.5, 400, ui.c.faint);
    title(ui, &mut a, tr("AI limits"), "");
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    a.cut_top(4.0);
    if plans(st).next().is_none() {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st)));
}
fn plan(ui: &mut Ui, r: Rect, p: &Plan) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    ui.card(r);
    let mut q = r.inset(15.0, 13.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = 22.0;
    // The program of that service lends its icon, if it is here.
    let app = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&p.maker)).or_else(|| st.apps.iter().find(|a| a.name.starts_with(&p.maker)));
    let icon = h.cut_left(22.0);
    match app {
        Some(a) => ui.picture(&IconRef::App(a.id.clone()), icon),
        None => letter(ui.p, &c, &p.maker, icon),
    }
    h.cut_left(9.0);
    if now - p.seen > 1800 {
        let old = format!("{} {}", tr("Last seen"), span(now - p.seen));
        let w = ui.p.measure(&old, 11.5, 400) + 4.0;
        ui.right(&old, h.cut_right(w), 11.5, 400, c.faint);
    }
    let w = ui.p.measure(&p.name, 14.0, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), 14.0, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, 12.0, 400, c.faint);
    }
    for w in &p.windows {
        let mut l = q.cut_top(LIMIT);
        let w = w.current(now);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        ui.right(&percent(shown), t.cut_right(42.0), 13.0, 600, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => format!("{} {}", tr("resets in"), span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, 12.0, 400) + 6.0;
        ui.right(&when, t.cut_right(long), 12.0, 400, c.faint);
        ui.text(&window_name(&w), t, 13.0, 400, c.dim);
        let bar = rect(l.x, l.y + 5.0, l.w, 7.0);
        ui.p.fill(bar, 3.5, load_track(&c, v));
        if shown > 0.0 {
            ui.p.fill(rect(bar.x, bar.y, (bar.w * shown.min(1.0)).max(7.0), 7.0), 3.5, load_color(&c, v));
        }
        // Where an even pace would be by now.
        if let Some(g) = w.gone(now) {
            let x = bar.x + bar.w * st.cfg.ai.shown(g);
            ui.p.fill(rect(x.clamp(bar.x + 1.0, bar.right() - 3.0), bar.y - 2.0, 2.0, 11.0), 1.0, c.text.alpha(0.55));
        }
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), 12.0, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(
            &plural(p.spare as u64, "reset left to use", "resets left to use", ["reset do wykorzystania", "resety do wykorzystania", "resetów do wykorzystania"]),
            q.cut_top(LINE),
            12.0,
            400,
            c.dim,
        );
    }
}

fn github(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let user = &st.cfg.feeds.github;
    title(ui, &mut a, "GitHub", user);
    if user.is_empty() || st.github.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 46.0), g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
        ui.button(a.cut_bottom(36.0), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>();
    let row = a.cut_top(56.0).columns(3, 8.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Today"), sum(1)), (tr("Week"), sum(7)), (tr("Streak"), streak(st, today))]) {
        ui.card(r);
        ui.text(&v.to_string(), rect(r.x + 13.0, r.y + 7.0, r.w - 20.0, 24.0), 18.0, 600, c.text);
        ui.text(l, rect(r.x + 13.0, r.y + 31.0, r.w - 20.0, 16.0), 11.5, 400, c.dim);
    }
    a.cut_top(12.0);
    let weeks = 24;
    let first = today.week_start(st.cfg.general.week_starts_monday).add(-(weeks - 1) * 7);
    let cell = (a.w + 3.0) / weeks as f32;
    for d in &st.github {
        let n = d.0.days() - first.days();
        if n >= 0 && d.0 <= today {
            ui.p.fill(rect(a.x + (n / 7) as f32 * cell, a.y + (n % 7) as f32 * cell, cell - 3.0, cell - 3.0), 3.4, level_color(&c, d.1));
        }
    }
    let area = rect(a.x, a.y, a.w, 7.0 * cell);
    ui.spot(area, tr("Open profile"), 6.0, Act::Url(format!("https://github.com/{user}"))).glow = None;
}
fn streak(st: &State, today: Date) -> u64 {
    let n = |d: Date| st.github.iter().find(|x| x.0 == d).map_or(0, |x| x.2);
    // Today does not break the streak until it is over.
    let start = if n(today) > 0 { 0 } else { 1 };
    (start..400i64).take_while(|i| n(today.add(-i)) > 0).count() as u64
}

fn screen(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.screen_day);
    let mut h = a.cut_top(34.0);
    a.cut_top(6.0);
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
    if st.screen_day < 0 {
        ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        h.cut_right(30.0);
    }
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => smooth_core::i18n::long_date(day),
    };
    ui.text(tr("Screen time"), h, 15.0, 600, c.text);
    let mut t = a.cut_top(60.0);
    ui.text(&span(st.screen.total(day)), rect(t.x, t.y, t.w, 34.0), 28.0, 600, c.text);
    ui.text(&name, rect(t.x, t.y + 35.0, t.w, 18.0), 12.5, 400, c.dim);
    t = a.cut_top(118.0);
    a.cut_top(8.0);
    let first = day.week_start(st.cfg.general.week_starts_monday);
    let week: Vec<_> = (0..7).map(|i| first.add(i)).collect();
    let max = week.iter().map(|d| st.screen.total(*d)).max().unwrap_or(0).max(3600) as f32;
    for (d, r) in week.into_iter().zip(t.columns(7, 8.0)) {
        let v = st.screen.total(d) as f32 / max;
        let bar = rect(r.x + 4.0, r.y, r.w - 8.0, r.h - 24.0);
        ui.p.fill(bar, 8.0, c.card);
        let q = rect(bar.x, bar.bottom() - (bar.h * v).max(if v > 0.0 { 8.0 } else { 0.0 }), bar.w, (bar.h * v).max(8.0));
        if v > 0.0 {
            ui.p.fill(q, 8.0, if d == day { c.accent } else { c.accent.alpha(0.38) });
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(r.x - 4.0, r.bottom() - 19.0, r.w + 8.0, 16.0),
            11.0,
            if d == day { 600 } else { 400 },
            if d == day { c.text } else { c.faint },
        );
        if d <= today {
            ui.spot(r, &format!("{}: {}", weekday(d.weekday()), span(st.screen.total(d))), 9.0, Act::ScreenDay(d.days() - today.days())).role = Role::Radio(d == day);
        }
    }
    let top = st.screen.top(day, 6);
    if top.is_empty() {
        ui.text(tr("Nothing recorded that day"), a.cut_top(38.0), 13.0, 400, c.faint);
    }
    for (id, s) in top {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(id.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&span(s), r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&id), r, 13.0, 400, c.text);
    }
}

/// A preview represents the whole app. Never guess between two sessions or use the current player as a fallback.
fn preview_player<'a>(st: &'a State, id: &str) -> Option<&'a Player> {
    if !st.cfg.home.media || st.players.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    let mut matches = st.players.iter().filter(|p| smooth_core::tasks::media_owner(&p.app, windows.clone()) == Some(id));
    let p = matches.next()?;
    (matches.next().is_none() && (p.can_prev || p.can_play_pause || p.can_next)).then_some(p)
}

/// All windows of one app, as live pictures.
fn preview_columns(ctx: Ctx) -> usize {
    (((ctx.w - 36.0) / 236.0) as usize).clamp(1, 4)
}
fn app_windows(ui: &mut Ui, id: &str) {
    let (st, c) = (ui.st, ui.c);
    let list = st.windows_on(id, ui.ctx.monitor);
    let mut area = ui.p.area();
    // Keep live previews and playback controls. Their footer is the same dock tooltip.
    let text = super::dock_tip::application(st, id);
    let (width, height) = super::dock_tip::size(ui.p.shared(), &text, ui.ctx.w - 2. * crate::layout::MARGIN);
    super::dock_tip::draw(ui, &text, area.cut_bottom(height).center(width, height));
    let player = preview_player(st, id);
    if let Some(p) = player {
        let keys = area.cut_bottom(TRANSPORT).offset(0.0, -10.0);
        let cmd = |b| Cmd::Preview(p.key, b);
        let toggle = if p.playing { Button::Pause } else { Button::Play };
        super::home::transport_keys(ui, keys, p.playing, p.can_prev.then(|| cmd(Button::Previous)), p.can_play_pause.then(|| cmd(toggle)), p.can_next.then(|| cmd(Button::Next)));
    }
    let cols = preview_columns(ui.ctx);
    let left = ((area.w - list.len().min(cols) as f32 * 236.) * 0.5 + 3.).max(0.);
    let rows = list.len().div_ceil(cols).max(1);
    let step = ((area.h - 20.0) / rows as f32).min(176.0);
    for (n, w) in list.iter().enumerate() {
        let r = rect(left + (n % cols) as f32 * 236.0, 13.0 + (n / cols) as f32 * step, PREVIEW.0, step - 6.0);
        let on = w.hwnd == st.active;
        if on {
            ui.p.fill(r, 15.0, c.accent.alpha(0.18));
        }
        ui.spot(r, &w.title, 15.0, Act::Window(w.hwnd)).role = Role::Radio(on);
        preview(ui, w, r, true, player);
    }
}
/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, r: Rect, closes: bool, player: Option<&Player>) {
    let mut h = rect(r.x + 10.0, r.y + 4.0, r.w - 14.0, 28.0);
    let x = h.cut_right(26.0);
    if closes {
        ui.icon_button(x.center(24.0, 24.0), g::CLOSE, &format!("{} {}", tr("Close"), w.title), Act::CloseWindow(w.hwnd));
    }
    ui.text(&w.title, h, 12.0, 400, ui.c.text);
    let shot = rect(r.x + 8.0, r.y + 34.0, r.w - 16.0, r.h - 42.0);
    if shot.h <= 0.0 {
        return;
    }
    ui.p.fill(shot, 9.0, ui.c.card);
    if !w.minimized {
        ui.out.thumbs.push((w.hwnd, shot));
    } else if let Some(id) = ui.st.owner.get(&w.hwnd) {
        if let (Some(p), Some(t), Some(cover)) = (player, &ui.st.track, &ui.st.cover) {
            if shot.h > 24.0 && p.app.eq_ignore_ascii_case(&t.app) {
                let side = (shot.h - 16.0).min(104.0);
                let tint = music_color(ui.st);
                ui.p.fill_gradient(shot, 9.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.08))], true);
                ui.p.image(&cover.1, shot.center(side, side), 10.0, 1.0);
                return;
            }
        }
        if id == crate::dock::FOLDERS {
            ui.picture(&IconRef::File(w.exe.clone()), shot.center(40.,40.));
        }else{
            ui.picture(&IconRef::App(id.clone()), shot.center(40.0, 40.0));
        }
    }
}

fn desk_work_body_height(st: &State) -> f32 {
    let banner = if st.hub_msg.is_empty() { 0.0 } else { 36.0 };
    let tasks = if st.hub.tasks.is_empty() { 52.0 } else { st.hub.tasks.len() as f32 * 54.0 };
    let arts = if st.hub.articles.is_empty() { 46.0 } else { st.hub.articles.len() as f32 * 44.0 };
    banner + 26.0 + 4.0 + tasks + 14.0 + 26.0 + 6.0 + 34.0 + 10.0 + 20.0 + 4.0 + arts + 14.0
}

pub fn body(ui: &mut Ui, w: &What) {
    let st = ui.st;
    let c = ui.c;
    let mut a = ui.p.area();
    if *w == What::Widget(Island::DeskWork) {
        // Live feedback banner if a dispatch was just triggered
        if !st.hub_msg.is_empty() {
            let banner = a.cut_top(30.0).inset(0.0, 2.0);
            ui.p.fill(banner, 6.0, c.accent.alpha(0.18));
            ui.text(&st.hub_msg, banner.inset(10.0, 0.0), 12.0, 500, c.accent);
            a.cut_top(6.0);
        }

        // Section 1: 今日分工工作台 (1, 2, 3, 4, 5 + 每条右侧「一键安排」)
        let mut s1 = a.cut_top(26.0);
        let full_wb = s1.cut_right(86.0).center(84.0, 22.0);
        ui.button(full_wb, None, "完整分工台", Kind::Quiet, Act::Workbench("http://127.0.0.1:4399/workbench.html".into()));
        ui.text(&format!("📋 今日分工工作台（{} 项）", st.hub.tasks.len()), s1, 13.0, 600, c.text);
        a.cut_top(4.0);

        if st.hub.tasks.is_empty() {
            let empty_r = a.cut_top(52.0);
            ui.card(empty_r);
            ui.center(
                if st.hub.online { "今日暂无待办分工任务，点击右上角「完整分工台」新建" } else { "正在等待本机 T3 · CareyDock (127.0.0.1:4399) 启动同步…" },
                empty_r,
                12.0,
                400,
                c.dim,
            );
        } else {
            for (idx, t) in st.hub.tasks.iter().enumerate() {
                let row_r = a.cut_top(54.0).inset(0.0, 3.0);
                ui.card(row_r);
                let mut q = row_r.inset(11.0, 7.0);
                let btn_label = if !t.dispatched_thread_id.is_empty() { "进入对话" } else { "一键安排" };
                let btn_kind = if !t.dispatched_thread_id.is_empty() { Kind::Normal } else { Kind::Primary };
                let btn_r = q.cut_right(78.0).center(74.0, 28.0);
                ui.button(btn_r, None, btn_label, btn_kind, Act::DispatchTask(st.hub.date.clone(), t.id.clone()));
                q.cut_right(8.0);
                ui.text(&format!("{}. {}", idx + 1, t.title), q.cut_top(19.0), 12.5, 600, c.text);
                let meta = if t.machine.is_empty() {
                    format!("状态：{}", t.status)
                } else {
                    format!("状态：{} · 工位：{}", t.status, t.machine)
                };
                ui.text(&meta, q, 11.0, 400, c.dim);
            }
        }

        a.cut_top(14.0);

        // Section 2: MediaDock 新媒体运营工作台 (功能区 + 最近 5 篇文章直达 T3 媒体台)
        let mut s2 = a.cut_top(26.0);
        let full_md = s2.cut_right(86.0).center(84.0, 22.0);
        ui.button(full_md, None, "打开媒体台", Kind::Quiet, Act::OpenMediaFeature(4));
        ui.text("✨ 新媒体运营工作台（MediaDock）", s2, 13.0, 600, c.text);
        a.cut_top(6.0);

        // 5 MediaDock feature pills in a clean row
        let mod_row = a.cut_top(34.0);
        let cols = mod_row.columns(crate::careydesk::MEDIA_MODULES.len(), 6.0);
        for (i, ((label, _), cell)) in crate::careydesk::MEDIA_MODULES.iter().zip(cols).enumerate() {
            ui.button(cell, None, label, Kind::Normal, Act::OpenMediaFeature(i));
        }
        a.cut_top(10.0);

        ui.text(&format!("最近文章（{} 篇 · 点击打开 T3 媒体工作台对应条目）", st.hub.articles.len()), a.cut_top(20.0), 11.5, 500, c.dim);
        a.cut_top(4.0);

        if st.hub.articles.is_empty() {
            let empty_r = a.cut_top(46.0);
            ui.card(empty_r);
            ui.center("暂无已导入文章（在 T3 生成文章后会自动同步至此处）", empty_r, 12.0, 400, c.dim);
        } else {
            for (idx, art) in st.hub.articles.iter().enumerate() {
                let row_r = a.cut_top(44.0).inset(0.0, 2.5);
                ui.card(row_r);
                let mut q = row_r.inset(11.0, 6.0);
                let tag = format!("{} · {}", art.platform, if art.created.is_empty() { "最近" } else { &art.created });
                let tw = ui.p.measure(&tag, 10.5, 400) + 12.0;
                ui.right(&tag, q.cut_right(tw), 10.5, 400, c.dim);
                q.cut_right(6.0);
                ui.text(&format!("{}. {}", idx + 1, art.title), q, 12.5, 500, c.text);
                ui.spot(row_r, &art.title, 8.0, Act::OpenMediaArticle(art.id, art.title.clone()));
            }
        }
        return;
    }
    if *w == What::Widget(Island::Ai) {
        let all: Vec<_> = plans(st).cloned().collect();
        for p in &all {
            let r = a.cut_top(plan_height(p, utc(st)));
            plan(ui, rect(r.x, r.y, r.w, r.h - 10.0), p);
        }
        return;
    }
    if *w != What::Widget(Island::Wallpaper) {
        return;
    }
    for row in st.wallpapers.chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(88.0).columns(3, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 8.0);
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.p.fill(r, 12.0, ui.c.card),
            }
            let name = smooth_platform::util::file_stem(p);
            ui.spot(r, &name, 12.0, Act::Wallpaper(p.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> State {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        st.owner.insert(1, "Player".into());
        st.wins.push(Win { hwnd: 1, title: "Other.exe".into(), aumid: "Player.Id".into(), exe: r"C:\Apps\Player.exe".into(), pid: 1, minimized: false, monitor: 1 });
        for (key, app) in [(1, "Other.exe"), (2, "player.EXE")] {
            st.players.push(Player { key, app: app.into(), playing: key == 1, can_play_pause: true, can_prev: false, can_next: false });
        }
        st
    }

    #[test]
    fn shared_executable_does_not_target_another_profile() {
        let mut st = example();
        st.owner.insert(2, "Work".into());
        st.wins.push(Win { hwnd: 2, aumid: "Work.Id".into(), ..st.wins[0].clone() });
        assert!(preview_player(&st, "Player").is_none());
        assert!(preview_player(&st, "Work").is_none());
        st.players[1].app = "Work.Id".into();
        assert!(preview_player(&st, "Player").is_none());
        assert_eq!(preview_player(&st, "Work").unwrap().key, 2);
    }

    #[test]
    fn preview_targets_the_owner_even_when_paused() {
        let mut st = example();
        assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        assert!(preview_player(&st, "Unrelated").is_none());
        for name in ["PLAYER.ID", "player", r"C:\Apps\Player.exe"] {
            st.players[1].app = name.into();
            assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        }
        st.players.pop();
        assert!(preview_player(&st, "Player").is_none());
    }

    #[test]
    fn preview_has_no_controls_for_ambiguous_disabled_or_read_only_sessions() {
        let mut st = example();
        st.players[0].app = "Player.exe".into();
        assert!(preview_player(&st, "Player").is_none());
        st.players.pop();
        st.cfg.home.media = false;
        assert!(preview_player(&st, "Player").is_none());
        st.cfg.home.media = true;
        st.players[0].can_play_pause = false;
        assert!(preview_player(&st, "Player").is_none());
        st.players[0].can_next = true;
        assert!(preview_player(&st, "Player").is_some());
    }

    #[test]
    fn preview_reserves_one_row_per_app_and_respects_screen_height() {
        let mut st = example();
        let mut ctx = Ctx { w: 1366.0, h: 768.0, monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        let height = size(&st, ctx, &what).1;
        st.cfg.home.media = false;
        assert_eq!(height, size(&st, ctx, &what).1 + TRANSPORT);
        st.cfg.home.media = true;
        ctx.h = 300.0;
        assert_eq!(size(&st, ctx, &what).1, height);
        let fit = crate::layout::popover(&st, ctx, Rect::default(), size(&st, ctx, &what));
        assert_eq!(fit.h, 220.0);
    }
}
