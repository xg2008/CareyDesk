//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

pub fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::TopBar => (g::WINDOW, "顶栏与灵动岛"),
        Page::Player => (g::HEADPHONES, "播放器与歌词"),
        Page::Widgets => (g::APPS, "桌面项目分区"),
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, "外观与任务栏"),
        Page::Groups => (g::FOLDER, "分类与图标"),
        Page::Home => (g::HOME, "工具与剪贴板"),
        Page::Search => (g::SEARCH, "搜索与抽屉"),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::Sync => (g::SHIELD, "配置同步"),
        Page::Tools => (g::SPEED, tr("Utilities")),
        Page::About => (g::INFO, "关于与维护"),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(smooth_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    let step = nav.h / Page::ALL.len() as f32;
    for x in Page::ALL {
        let r = nav.cut_top(step).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            crate::tactile3d::draw_tactile_pill(ui.p, r, ui.st.material());
            ui.out.ring = Some((r, r.h * 0.5));
        }
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        crate::tactile3d::relief(self.ui.p, r.inset(1., 0.), self.ui.st.material(), ROW_RADIUS);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::DeskAi => "AI 软件",
        Island::DeskWork => "Carey 与工具",
        Island::DeskChat => "聊天",
        Island::DeskWeb => "浏览器",
        Island::DeskCloud => "网盘",
        Island::DeskMedia => "视频与音乐",
        Island::DeskGames => "游戏",
        Island::DeskCustom1 => "自定义分类 1",
        Island::DeskCustom2 => "自定义分类 2",
        Island::DeskCustom3 => "自定义分类 3",
        Island::DeskCustom4 => "自定义分类 4",
        Island::DeskFolders => "AI 文件夹",
        Island::DeskIme => "输入法",
        Island::DeskHome => "回到桌面",
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
    }
}

fn icon_controls(l: &mut List) {
    let cfg = &l.ui.st.cfg;
    l.pick("图标风格", "", picks!(cfg.bar.icon_style, bar.icon_style; "3D 触感微雕塑" => IconStyle::Tactile3D, "3D 果冻" => IconStyle::Jelly3D, "原版" => IconStyle::Classic));
    l.toggle("深色时使用半透明冰晶", "材质跟随系统时生效", cfg.bar.prefer_frost, |c| c.bar.prefer_frost ^= true);
    l.toggle("中间应用按分类竖杠分隔", "沿用 App 抽屉的分类顺序，同类应用可拖动排序", cfg.bar.group_apps, |c| c.bar.group_apps ^= true);
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::TopBar => {
            let t = &cfg.top_bar;
            macro_rules! option {
                ($label:literal,$key:ident) => {
                    l.toggle($label, "", t.$key, |c| c.top_bar.$key ^= true)
                };
            }
            l.section("顶栏");
            l.toggle("显示顶栏", "默认关闭", t.enabled, |c| c.top_bar.enabled ^= true);
            option!("在所有显示器上显示", all_screens);
            option!("预留屏幕顶部空间", reserve_space);
            option!("全屏时自动隐藏", hide_in_fullscreen);
            l.section("灵动岛");
            option!("显示灵动岛", island_enabled);
            l.pick("外观形态", "", picks!(t.island_style,top_bar.island_style;"悬浮灵动岛"=>IslandStyle::Floating,"贴顶刘海"=>IslandStyle::Notch));
            option!("显示单行歌词", island_lyrics);
            l.section("状态与快捷操作");
            option!("隐私指示灯", privacy_dots);
            option!("搜索按钮", show_search);
            option!("点击最右角显示桌面", show_desktop_corner);
            l.section("顶栏与底栏联动");
            option!("开启灵动岛时隐藏底栏重复状态", auto_dedup_bottom_status);
            option!("将动态提醒送到顶部灵动岛", route_alerts_to_island);
        }
        Page::Player => {
            let lyrics = &cfg.lyrics;
            l.toggle("启用同步歌词", "", lyrics.enabled, |c| c.lyrics.enabled ^= true);
            l.toggle("旋转黑胶唱片", "", lyrics.vinyl_style, |c| c.lyrics.vinyl_style ^= true);
            l.toggle("双语歌词翻译", "", lyrics.bilingual, |c| c.lyrics.bilingual ^= true);
            l.section("歌词源优先级");
            for (idx, &src) in lyrics.sources.iter().enumerate() {
                if let Some(mut row) = l.row(&format!("{}    {}", idx + 1, super::player::source(src)), "", 80.0) {
                    for (up, glyph, label) in [(false, g::DOWN, "下移"), (true, g::UP, "上移")] {
                        let b = row.cut_right(40.0).center(32.0, 32.0);
                        if (up && idx > 0) || (!up && idx + 1 < lyrics.sources.len()) {
                            l.ui.icon_button(b, glyph, label, Act::Set(Rc::new(move |c| c.lyrics.move_source(idx, up))));
                        } else {
                            l.ui.p.icon(glyph, b, 15.0, st.pal.faint);
                        }
                    }
                }
            }
            if let Some(mut row) = l.row("默认歌词偏移", "正值提前显示，点击数值归零", 230.0) {
                super::player::offset(l.ui, row.cut_right(230.0).center(230.0, 32.0), lyrics.default_offset_ms, true);
            }
            l.section("汽水音乐");
            let mut row = l.a.cut_top(42.0).inset(0.0, 4.0);
            if !l.dry {
                l.ui.button(row.cut_right(138.0), None, "导入并缓存歌词", Kind::Primary, Act::Submit(Field::QishuiShare));
                row.cut_right(8.0);
                l.ui.field(row, Field::QishuiShare, "分享文本或链接，留空读取剪贴板", Some(g::LINK), 13.0);
            }
            l.note(st.lyrics_notice.as_deref().unwrap_or(if st.lyrics_loading { "正在获取歌词…" } else { "有歌曲播放时，导入的歌词也会关联到当前歌曲。" }));
            l.button("本地歌词", "", "粘贴 LRC", Act::ImportLrc);
            l.button("播放器", "", "打开黑胶播放器", Act::Open(What::Player { fullscreen: false }));
            l.button("沉浸模式", "", "进入全屏歌词", Act::Open(What::Player { fullscreen: true }));
        }
        Page::Widgets => {
            let f = &cfg.fences;
            l.section("桌面项目分区");
            l.button(
                "新建项目分区默认存放位置",
                &f.default_project_fence_root.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "用户桌面".into()),
                "选择文件夹",
                Act::Browse(crate::pick::Purpose::DefaultRoot),
            );
            l.toggle("创建桌面快捷方式", "新建非桌面项目时，生成标准 .lnk", f.desktop_links, |c| c.fences.desktop_links ^= true);
            l.toggle("双击桌面空白处显隐分区", "只切换鼠标所在屏幕", f.double_click_desktop_hide, |c| c.fences.double_click_desktop_hide ^= true);
            l.toggle("桌面原图标去重", "显示项目分区时隐藏对应的桌面图标", f.dedup_desktop, |c| c.fences.dedup_desktop ^= true);
            l.button("新建项目分区", "创建独立的物理项目目录", "新建", Act::AddFence);
            l.toggle("收纳分区", "双击标题栏卷起，拖动边缘调整大小", f.enabled, crate::fences::toggle);
            if f.enabled {
                for (i, z) in f.zones.iter().enumerate() {
                    let detail = z.root().unwrap_or("虚拟分区");
                    if let Some(mut r) = l.row(&z.title, detail, 194.0) {
                        for (glyph, label, act) in [
                            (g::DELETE, "删除分区，保留文件", crate::fences::remove(i)),
                            (g::EDIT, "重命名", Act::Open(What::RenameFence(i))),
                            (g::SETTINGS, "分区设置", Act::Open(What::Project(crate::project::Panel::Settings(i)))),
                            (if z.locked { g::LOCK } else { g::PIN }, "锁定或解锁位置", crate::fences::change(i, |z| z.locked ^= true)),
                            (if z.collapsed { g::DOWN } else { g::UP }, if z.collapsed { "展开收纳区" } else { "收纳为横条" }, Act::FenceStow(i)),
                        ] {
                            l.ui.icon_button(r.cut_right(38.0).center(32.0, 32.0), glyph, label, act).tip = Some(label.into());
                        }
                    }
                }
                l.note("绑定目录后，拖入的文件会复制到该目录，重名文件会跳过。右键分区可解除绑定。");
            }
            l.section("小组件布局");
            let w = &cfg.widgets;
            l.toggle("锁定小组件位置", "", w.locked, |c| c.widgets.locked ^= true);
            l.toggle("模拟表盘时钟", "", w.clock_analog, |c| c.widgets.clock_analog ^= true);
            l.button(
                "布局",
                "保留已启用的小组件和倒计时",
                "重置默认布局",
                Act::Set(Rc::new(|c| {
                    for item in &mut c.widgets.items {
                        item.placed = false;
                        item.x = 0.0;
                        item.y = 0.0;
                        item.size = WidgetSize::Small;
                    }
                })),
            );
            l.section("桌面小组件");
            for item in &w.items {
                let kind = item.kind;
                let label = super::desktop_widgets::name(kind);
                if let Some(mut row) = l.card(label, "", 236.0) {
                    l.ui.toggle(row.cut_right(72.0), ROW_PAD, ROW_RADIUS, item.enabled, label, super::desktop_widgets::change(kind, |w| w.enabled ^= true));
                    let options = [("小", WidgetSize::Small), ("中", WidgetSize::Medium), ("大", WidgetSize::Large)]
                        .map(|(s, size)| (s.into(), item.size == size, super::desktop_widgets::change(kind, move |w| w.size = size)));
                    l.ui.segments(row.cut_right(156.0).center(156.0, 32.0), &options);
                }
            }
            l.section("倒计时");
            let mut row = l.a.cut_top(42.0).inset(0.0, 4.0);
            if !l.dry {
                l.ui.button(row.cut_right(82.0), Some(g::ADD), "添加", Kind::Primary, Act::Submit(Field::CountdownDate));
                row.cut_right(8.0);
                l.ui.field(row.cut_right(170.0), Field::CountdownDate, "2027-01-01", Some(g::CALENDAR), 13.0);
                row.cut_right(8.0);
                l.ui.field(row, Field::CountdownTitle, "倒计时标题", None, 13.0);
            }
            if let Some(msg) = st.countdown_error {
                l.note(msg);
            }
            for (idx, item) in w.countdowns.iter().enumerate() {
                l.button(
                    &item.title,
                    &item.target_date,
                    "删除",
                    Act::Set(Rc::new(move |c| {
                        if idx < c.widgets.countdowns.len() {
                            c.widgets.countdowns.remove(idx);
                        }
                    })),
                );
            }
        }
        Page::General => {
            l.section(tr("Basics"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "中文" => Lang::Zh, "English" => Lang::En, "Polski" => Lang::Pl));
            l.button("默认音乐播放器", crate::app_picker::default_player(st), "选择应用", Act::Open(What::Menu(Menu::Players)));
            l.field(tr("What to call you"), &super::bar::greeting(st), Field::Name, "你的称呼");
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides everything and lets go of the keyboard while a game is full screen"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Look => {
            l.section(tr("Glass"));
            let presets = [
                (tr("Classic"), GlassPreset::Classic),
                (tr("Dark"), GlassPreset::Dark),
                (tr("Gaussian blur"), GlassPreset::GaussianBlur),
                (tr("Liquid dark"), GlassPreset::LiquidGlassDark),
                (tr("Liquid light"), GlassPreset::LiquidGlassLight),
            ];
            let row = l.a.cut_top(44.0);
            if !l.dry {
                let options = presets.map(|(label, preset)| (label.to_owned(), cfg.look.preset == preset, Act::Set(Rc::new(move |c| c.look.preset = preset))));
                l.ui.segments(row.inset(0.0, 5.0), &options);
            }
            l.button("材质主题", "底栏、浮层和伴生工具共用所选材质", "选择材质", Act::Open(What::Menu(Menu::Material)));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            accent(l);
            l.section("任务栏");
            icon_controls(l);
            l.toggle("顶部菜单栏", "默认关闭，更多选项见「顶栏与灵动岛」", cfg.top_bar.enabled, |c| c.top_bar.enabled ^= true);
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            use MaterialMode::*;
            use MaterialTheme::*;
            use WallpaperMode as Wall;
            let theme = st.material();
            let manual = Manual(theme);
            l.pick(
                "材质模式",
                "",
                &[
                    ("跟随系统", cfg.bar.material_mode == FollowSystem, Rc::new(|c| c.bar.material_mode = FollowSystem)),
                    ("手动指定", cfg.bar.material_mode == manual, Rc::new(move |c| c.bar.material_mode = manual)),
                ],
            );
            l.section("材质主题");
            let row = l.a.cut_top(54.);
            if !l.dry {
                for (r, (label, m)) in row.inset(3., 5.).columns(3, 10.).into_iter().zip([("哑光黑曜石", MatteObsidian), ("陶瓷白", PorcelainWhite), ("半透明冰晶", TranslucentFrost)]) {
                    let c = crate::tactile3d::palette(m);
                    l.ui.p.fill(r, 22., c.solid);
                    crate::tactile3d::draw_tactile_pill(l.ui.p, r, m);
                    let mut a = r.inset(12., 0.);
                    let well = a.cut_left(30.).center(26., 26.);
                    crate::tactile3d::draw_recessed_well(l.ui.p, well, m);
                    if theme == m {
                        l.ui.p.icon(g::CHECK, well, 14., c.accent);
                        l.ui.p.stroke(r, 22., 1.6, l.ui.c.accent);
                    }
                    l.ui.center(label, a, 13., 600, c.text);
                    l.ui.spot(r, label, 22., Act::Set(Rc::new(move |c| c.bar.material_mode = Manual(m)))).role = Role::Radio(theme == m);
                }
            }
            icon_controls(l);
            l.section("动态壁纸");
            let wall = cfg.bar.wallpaper;
            let slot = crate::backdrop::slot(wall, theme);
            let row = l.a.cut_top(44.);
            if !l.dry {
                let items = [("跟随材质", Wall::FollowMaterial), ("固定黑金", Wall::BlackGold), ("固定白金", Wall::WhiteGold), ("固定暗影", Wall::Shadow), ("关闭", Wall::Off)]
                    .map(|(s, v)| (s.to_owned(), v == wall, Act::Set(Rc::new(move |c| c.bar.wallpaper = v))));
                l.ui.segments(row.inset(0., 4.), &items);
            }
            l.toggle("播放动态壁纸", "关闭后仅使用静态图片", cfg.bar.wallpaper_video, |c| c.bar.wallpaper_video ^= true);
            l.toggle("白羊目光与下巴缓慢跟随鼠标（白金/半透版）", "", cfg.bar.gaze, |c| c.bar.gaze ^= true);
            if !l.dry {
                let ready = crate::backdrop::resolve(slot, cfg.bar.wallpaper_video).is_some();
                let label = match slot {
                    MatteObsidian => "黑金",
                    PorcelainWhite => "白金",
                    TranslucentFrost => "暗影",
                };
                let state = if ready { "已就绪" } else { "未安装，保留系统壁纸" };
                l.button(&format!("壁纸包 · {label} · {state}"), "支持 MP4、JPG、PNG 和 WebP", "导入本地壁纸", Act::Browse(crate::pick::Purpose::Wallpaper(slot)));
            } else {
                l.a.cut_top(62.);
            }
            l.button("CareyDesk-wallpapers.zip", l.ui.st.pack_status, "从 Release 按需下载", Act::DownloadWallpapers);
            l.section("配套金属光标");
            let row = l.a.cut_top(44.);
            if !l.dry {
                let items = ["跟随材质", "固定黑金", "固定白金", "固定透明", "关闭"]
                    .into_iter()
                    .zip(CursorMode::ALL)
                    .map(|(name, &v)| (name.to_owned(), cfg.bar.cursor == v, Act::Set(Rc::new(move |c| c.bar.cursor = v))))
                    .collect::<Vec<_>>();
                l.ui.segments(row.inset(0., 4.), &items);
            }
            l.toggle("光标拖动流光特效", "拖拽、快速移动或点击时出现，全屏或省电时暂停", cfg.bar.cursor_trail, |c| c.bar.cursor_trail ^= true);
            l.pick("流光强度", "", picks!(cfg.bar.trail_strength,bar.trail_strength; "克制"=>TrailStrength::Subtle,"标准"=>TrailStrength::Standard));
            l.section("App 抽屉");
            l.pick("每行列数", "自动按屏幕分辨率调整", picks!(cfg.bar.drawer_columns,bar.drawer_columns; "自动"=>0,"7"=>7,"8"=>8,"9"=>9,"10"=>10,"11"=>11));
            if !cfg.bar.drawer_hidden.is_empty() {
                l.button("已隐藏的应用", &format!("共 {} 个", cfg.bar.drawer_hidden.len()), "全部恢复", Act::Set(Rc::new(|c| c.bar.drawer_hidden.clear())));
            }
            l.section(tr("Position"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.pick("壁纸适配", "", picks!(cfg.bar.wallpaper_fit,bar.wallpaper_fit;"智能宽屏"=>WallpaperFit::SmartUltrawide,"铺满"=>WallpaperFit::Cover,"完整"=>WallpaperFit::Contain));
            l.pick("回桌面范围", "悬停预览仅作用当前屏", picks!(cfg.bar.desktop_scope,bar.desktop_scope;"当前屏"=>DesktopScope::ActiveMonitor,"所有屏幕"=>DesktopScope::AllMonitors));
            l.toggle("副屏完整栏", "关闭后只显示本屏应用、日期时间与回桌面", cfg.bar.secondary_full, |c| c.bar.secondary_full ^= true);
            for m in smooth_platform::util::monitors() {
                let here = cfg.bar.policy(&m.name, m.primary);
                let choices = [("常显", DockPolicy::AlwaysShow), ("全屏隐藏", DockPolicy::SmartFullscreenAutoHide), ("禁用", DockPolicy::Disabled)];
                let items: Vec<Pick> = choices
                    .into_iter()
                    .map(|(name, v)| {
                        let device = m.name.clone();
                        let set: Change = Rc::new(move |c| {
                            c.bar.monitor_policies.insert(device.clone(), v);
                        });
                        (name, here == v, set)
                    })
                    .collect();
                l.pick(&format!("{} · {}×{}", if m.primary { "主屏" } else { "副屏" }, m.w, m.h), &m.name, &items);
            }
            l.toggle("主屏常显时全屏自动隐藏", "", cfg.bar.hide_in_fullscreen, |c| c.bar.hide_in_fullscreen ^= true);
            l.pick(
                "多屏模式",
                "",
                &[
                    (
                        "仅主屏",
                        !cfg.bar.follow_mouse && !cfg.bar.all_screens,
                        Rc::new(|c| {
                            c.bar.follow_mouse = false;
                            c.bar.all_screens = false;
                        }),
                    ),
                    (
                        "跟随鼠标屏",
                        cfg.bar.follow_mouse,
                        Rc::new(|c| {
                            c.bar.follow_mouse = true;
                            c.bar.all_screens = false;
                        }),
                    ),
                    (
                        "全部屏幕",
                        cfg.bar.all_screens,
                        Rc::new(|c| {
                            c.bar.follow_mouse = false;
                            c.bar.all_screens = true;
                        }),
                    ),
                ],
            );
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.pick(
                tr("Hide by itself"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section("底栏");
            l.note("左右拖动图标可在固定应用或临时应用内调整顺序。");
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            l.section(tr("Apps"));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if let Some(q) = l.row(tr("App icon size"), "", 250.0) {
                let size = cfg.bar.icon_size;
                let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
                let range = Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN;
                l.ui.slider(slider, (size - Bar::ICON_SIZE_MIN) / range, None, tr("App icon size"), Slide::IconSize);
                let color = l.ui.c.text;
                l.ui.right(&format!("{} px", size as u32), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Groups => {
            l.note("在这里管理应用分类，底栏按固定应用和当前运行应用排列。");
            l.section("新增与重置分类");
            if let Some(q) = l.row("新增自定义分类", "最多支持 4 个自定义分类槽位，输入名称后点新增或按回车", 310.0) {
                let add_r = rect(q.right() - 84.0, q.cy() - 16.0, 84.0, 32.0);
                let field_r = rect(add_r.x - 220.0, q.cy() - 17.0, 212.0, 34.0);
                l.ui.field(field_r, Field::CategoryNew, "例如：设计工具 / 剪辑", None, 13.0);
                l.ui.button(add_r, None, "新增分类", Kind::Primary, Act::CatAdd);
            }
            l.button("恢复 CareyDesk 默认分类与排序", "恢复从游戏到其他应用的八个默认分类及组内顺序", "恢复默认", Act::CatResetDefaults);

            l.section("分类列表（点击分类进行编辑，支持左右排序与显示开关）");
            let groups = crate::drawer::settings_groups(st);
            let total_cats = cfg.bar.categories.len();
            let sel = st.cat_selected.min(total_cats.saturating_sub(1));
            for (idx, cat) in cfg.bar.categories.iter().enumerate() {
                let is_sel = idx == sel;
                let count = groups[idx].len();
                let is_custom = matches!(cat.slot, Island::DeskCustom1 | Island::DeskCustom2 | Island::DeskCustom3 | Island::DeskCustom4);
                let mode_tag = if cat.customized { "自定义图标" } else { "智能识别" };
                let sub = format!("{} 个图标 · {} · {}", count, mode_tag, if cat.enabled { "已显示" } else { "已隐藏" });
                let title = if is_sel { format!("● {}（编辑中）", cat.name) } else { cat.name.clone() };
                let ctl_w = if is_custom { 286.0 } else { 232.0 };
                if let Some(q) = l.row(&title, &sub, ctl_w) {
                    let mut x = q.right();
                    if is_custom {
                        let del_r = rect(x - 50.0, q.cy() - 15.0, 50.0, 30.0);
                        x -= 56.0;
                        l.ui.button(del_r, None, "删除", Kind::Normal, Act::CatDelete(idx));
                    }
                    let vis_r = rect(x - 52.0, q.cy() - 15.0, 52.0, 30.0);
                    x -= 58.0;
                    l.ui.button(vis_r, None, if cat.enabled { "隐藏" } else { "显示" }, Kind::Normal, Act::CatToggle(idx));

                    let right_r = rect(x - 32.0, q.cy() - 15.0, 32.0, 30.0);
                    x -= 36.0;
                    if idx + 1 < total_cats {
                        l.ui.button(right_r, None, "→", Kind::Quiet, Act::CatMove(idx, 1));
                    }
                    let left_r = rect(x - 32.0, q.cy() - 15.0, 32.0, 30.0);
                    x -= 36.0;
                    if idx > 0 {
                        l.ui.button(left_r, None, "←", Kind::Quiet, Act::CatMove(idx, -1));
                    }
                    let edit_r = rect(x - 56.0, q.cy() - 15.0, 56.0, 30.0);
                    l.ui.button(edit_r, None, if is_sel { "当前" } else { "编辑" }, if is_sel { Kind::Primary } else { Kind::Normal }, Act::CatSelect(idx));
                }
            }

            if let Some(cat) = cfg.bar.categories.get(sel) {
                l.section(&format!("正在编辑分类：{}", cat.name));
                if let Some(q) = l.row("分类名称", "修改名称后点击保存或按回车", 310.0) {
                    let save_r = rect(q.right() - 84.0, q.cy() - 16.0, 84.0, 32.0);
                    let field_r = rect(save_r.x - 220.0, q.cy() - 17.0, 212.0, 34.0);
                    l.ui.field(field_r, Field::CategoryRename, &cat.name, None, 13.0);
                    l.ui.button(save_r, None, "保存名称", Kind::Primary, Act::CatRename(sel));
                }

                let current_apps = &groups[sel];
                l.section(&format!("分类内图标（{} 个）", current_apps.len()));
                if current_apps.is_empty() {
                    l.note("该分类暂无图标，请从下方「添加软件到本分类」归入。");
                } else {
                    let total_apps = current_apps.len();
                    for (ai, app_id) in current_apps.iter().enumerate() {
                        let name = st.app_name(app_id);
                        if let Some(q) = l.row(&name, "", 166.0) {
                            let mut x = q.right();
                            let rm_r = rect(x - 56.0, q.cy() - 15.0, 56.0, 30.0);
                            x -= 62.0;
                            l.ui.button(rm_r, None, "移出", Kind::Normal, Act::CatAppRemove(sel, app_id.clone()));
                            let dn_r = rect(x - 32.0, q.cy() - 15.0, 32.0, 30.0);
                            x -= 36.0;
                            if ai + 1 < total_apps {
                                l.ui.button(dn_r, None, "↓", Kind::Quiet, Act::CatAppMove(sel, app_id.clone(), 1));
                            }
                            let up_r = rect(x - 32.0, q.cy() - 15.0, 32.0, 30.0);
                            if ai > 0 {
                                l.ui.button(up_r, None, "↑", Kind::Quiet, Act::CatAppMove(sel, app_id.clone(), -1));
                            }
                        }
                    }
                }

                l.section(&format!("添加软件到「{}」", cat.name));
                l.field("搜索已安装软件", "输入软件名或路径关键字快速筛选", Field::CategoryAppFilter, "例如：微信 / Chrome / 剪映");
                let filter = st.draft(Field::CategoryAppFilter).trim().to_lowercase();
                let mut shown = 0usize;
                for app in &st.apps {
                    if current_apps.iter().any(|x| x == &app.id) {
                        continue;
                    }
                    if !filter.is_empty() && !app.name.to_lowercase().contains(&filter) && !app.target.to_lowercase().contains(&filter) {
                        continue;
                    }
                    l.button(&app.name, "", "+ 归入", Act::CatAppAdd(sel, app.id.clone()));
                    shown += 1;
                    if shown >= 24 {
                        break;
                    }
                }
                if shown == 0 {
                    l.note("没有匹配的未归类软件，请换个搜索词试试。");
                }
            }
        }
        Page::Home => {
            l.section("工具与剪贴板");
            l.toggle("剪贴板", "最近 10 条图文记录", cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            let s = &cfg.search;
            l.section("快速搜索");
            l.toggle("双击 Ctrl 打开搜索", "左右 Ctrl 均可，组合键和长按不会触发", s.double_ctrl_enabled, |c| c.search.double_ctrl_enabled ^= true);
            if s.double_ctrl_enabled {
                l.pick("双击间隔", "毫秒", picks!(s.double_ctrl_ms, search.double_ctrl_ms; "250" => 250, "350" => 350, "500" => 500));
            }
            l.toggle("拼音首字母与全拼", "输入 wx 或 weixin 查找微信", s.pinyin_search_enabled, |c| c.search.pinyin_search_enabled ^= true);
            l.toggle("Office 与 PDF 正文", "输入至少两个字符，或用 doc:关键词 只查正文", s.doc_content_search_enabled, |c| c.search.doc_content_search_enabled ^= true);
            if s.doc_content_search_enabled || (s.files && s.pinyin_search_enabled) {
                l.button("本地搜索目录", "用于拼音文件名与文档内容检索", "添加目录", Act::Browse(crate::pick::Purpose::Documents));
                for (i, dir) in s.doc_search_roots.iter().enumerate() {
                    l.button(
                        dir,
                        "",
                        "移除",
                        Act::Set(Rc::new(move |c| {
                            if i < c.search.doc_search_roots.len() {
                                c.search.doc_search_roots.remove(i);
                            }
                        })),
                    );
                }
            }
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section("App 抽屉");
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.button("Windows 更新", "本面板过滤更新提醒，暂停或恢复请在系统设置操作", "打开设置", Act::Url("ms-settings:windowsupdate".into()));
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; "4 s" => 4, "6 s" => 6, "10 s" => 10, "20 s" => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section("当前窗口置顶");
            l.toggle("置顶快捷键", "再按一次取消置顶", cfg.general.topmost_enabled, |c| c.general.topmost_enabled ^= true);
            l.field("自定义置顶组合键", "输入组合键并回车", Field::TopmostKey, "Alt + T");
            l.section("回桌面");
            l.toggle("启用全局快捷键", "再次按下恢复窗口", cfg.general.desktop_enabled, |c| c.general.desktop_enabled ^= true);
            l.field("自定义组合键", "输入组合键并回车，如 Ctrl + Shift + D", Field::DesktopKey, "Alt + `");
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), "Win+1–9、Win+A、Win+B、Win+S", cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, codes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.section(tr("What goes online"));
            l.note(tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::Tools => {
            let cv = &cfg.converter;
            l.section("离线格式转换");
            l.toggle("拖拽转换环", "图片或 Office、PDF 文档可拖入底栏或灵动岛", cv.ring_enabled, |c| c.converter.ring_enabled ^= true);
            if cv.ring_enabled {
                l.button("离线转换", "Win + Shift + I  ·  多张图片可合并为 PDF", "打开转换环", Act::Open(What::Convert));
                let path = cv.output_mode.output_dir().and_then(|p| p.to_str());
                l.button("输出目录", path.unwrap_or("原文件所在目录"), "选择目录", Act::Browse(crate::pick::Purpose::Output));
                if path.is_some() {
                    l.button("跟随原图", "", "恢复默认", Act::Set(Rc::new(|c| c.converter.output_mode = OutputMode::SameDirectory)));
                }
            }
            let t = &cfg.tools;
            let status = |exe| if smooth_platform::tools::tool_path(exe).is_some() { tr("Installed") } else { tr("Not found") };
            l.section(tr("Image viewer"));
            let label = tr("Use the instant photo viewer by default");
            if let Some(mut r) = l.card(label, &format!("CareyPhoto  ·  {}", status("CareyPhoto.exe")), 174.0) {
                let button = r.cut_right(116.0).center(94.0, 32.0);
                l.ui.toggle(r, 4.0, ROW_RADIUS, t.photo_viewer_default, label, Act::Set(Rc::new(|c| c.tools.photo_viewer_default ^= true)));
                if st.photo_available {
                    l.ui.button(button, None, tr("Open now"), Kind::Normal, Act::PhotoViewer).detail = label.into();
                }
            }
            l.note(tr("CareyDesk opens pictures directly. Windows keeps your existing choices. Turning this off restores associations changed by CareyDesk."));
            l.button(tr("System associations"), "", tr("Set in Windows Default apps"), Act::Url("ms-settings:defaultapps".into()));
            l.section(tr("Files and performance"));
            l.pick("任务管理器选择", "CareyTaskMgr 内置轻量版约 2.4 MiB", picks!(t.use_argus, tools.use_argus; "CareyTaskMgr" => false, "Argus" => true));
            l.note("Argus 官方便携版支持 30 天历史回溯与高刷曲线。首次打开时从 GitHub 独立下载，失败时使用内置任务管理器。");
            let rows: [(&str, &str, bool, fn(&mut Config), Act); 3] = [
                (tr("File manager"), "CareyFiles.exe", t.use_carey_files, |c| c.tools.use_carey_files ^= true, Act::Files),
                (tr("Task Manager"), if t.use_argus { crate::arroxy::ARGUS } else { "CareyTaskMgr.exe" }, t.enable_task_manager, |c| c.tools.enable_task_manager ^= true, Act::TaskManager),
                (tr("Disk usage"), "CareyDisk.exe", t.enable_disk_tools, |c| c.tools.enable_disk_tools ^= true, Act::DiskAnalyzer),
            ];
            for (label, exe, on, toggle, open) in rows {
                let sub = format!("{}  ·  {}", exe.trim_end_matches(".exe"), status(exe));
                if let Some(mut r) = l.card(label, &sub, 174.0) {
                    let button = r.cut_right(116.0).center(94.0, 32.0);
                    l.ui.toggle(r, 4.0, ROW_RADIUS, on, label, Act::Set(Rc::new(toggle)));
                    l.ui.button(button, None, tr("Open now"), Kind::Normal, open).detail = label.into();
                }
            }
            let sub = format!("CareyClean  ·  {}", status("CareyClean.exe"));
            if t.enable_disk_tools {
                l.button(tr("Disk maintenance"), &sub, tr("Open now"), Act::DiskCleaner);
            } else {
                let _ = l.row(tr("Disk maintenance"), &sub, 0.0);
            }
        }
        Page::Sync => {
            use crate::sync::{Command as Cmd, Mode};
            let s = &st.sync.draft;
            let saved = &st.sync.saved;
            l.section("端到端加密");
            let pass_sub = if !st.sync.pass_feedback.is_empty() {
                st.sync.pass_feedback.as_str()
            } else if st.sync.pass_dirty {
                "已修改，请点确认"
            } else {
                "留空沿用本机口令"
            };
            if let Some(q) = l.row("同步口令", pass_sub, 434.) {
                let hint = "输入同步口令（记住即可跨机还原）";
                l.ui.field(rect(q.right() - 434., q.cy() - 17., 296., 34.), Field::SyncPass, hint, None, 13.);
                if let Some(s) = l.ui.out.spots.last_mut() {
                    s.detail = "同步口令".into();
                }
                let label = if st.sync.reveal { "隐藏" } else { "显示" };
                l.ui.button(rect(q.right() - 130., q.cy() - 16., 60., 32.), None, label, Kind::Normal, Act::Sync(Cmd::Reveal)).detail = "同步口令".into();
                let confirm = l.ui.button(rect(q.right() - 62., q.cy() - 16., 62., 32.), None, "确认", Kind::Primary, Act::Sync(Cmd::ConfirmPass));
                confirm.detail = "确认同步口令".into();
                confirm.tip = Some("确认并保存同步口令".into());
            }
            if let Some(q) = l.row("备份位置", "自动模式优先使用网盘", 348.) {
                let items = [("自动", Mode::Auto), ("仅网盘目录", Mode::Drive), ("仅私有 GitHub", Mode::Github)].map(|(name, m)| (name.to_string(), s.mode == m, Act::Sync(Cmd::Select(m))));
                l.ui.segments(rect(q.right() - 348., q.cy() - 17., 348., 34.), &items);
            }
            if s.mode != Mode::Github {
                let path = s.folder.to_string_lossy();
                l.button("网盘目录", if path.is_empty() { "自动探测 Google Drive 中的 CareyDesk / Sync" } else { &path }, "选择目录", Act::Browse(crate::pick::Purpose::SyncFolder));
                if !path.is_empty() {
                    l.button("使用 Google Drive 默认位置", "", "恢复自动探测", Act::Sync(Cmd::Detect));
                }
            }
            if s.mode != Mode::Drive {
                l.section("私有 GitHub · 自动模式仅在网盘不可用时使用");
                l.field("仓库", "仅允许私有仓库", Field::SyncRepo, "owner/repo");
                l.field("分支", "", Field::SyncBranch, "main");
                l.field("访问令牌 PAT", "需要 Contents 读写权限，由 Windows 加密保管", Field::SyncPat, "留空沿用本机令牌");
            }
            l.section("每日备份");
            l.switch("每日定时自动备份", "按本机时间，错过后在当日启动时补备份", s.daily, Act::Sync(Cmd::Toggle));
            l.field("备份时间", "24 小时制，格式 HH:MM", Field::SyncTime, "22:00");
            l.note("同步称呼、外观、分类、固定项、布局、分区及快捷键。剪贴板、本机路径与凭据仅保存在本机。执行备份或还原也会保存同步设置。");
            if st.sync.busy {
                l.note("正在处理，请稍候…");
            } else {
                l.button("保存同步设置", "口令和令牌由 Windows 在本机加密保存", "保存", Act::Sync(Cmd::Save));
                l.button("上次备份", &saved.last, "立即备份", Act::Sync(Cmd::Backup));
                l.button("还原设置", "验证口令并自动备份本机配置后再应用", "从云端还原", Act::Sync(Cmd::Restore));
            }
            if !saved.status.is_empty() {
                l.note(&saved.status);
            }
        }
        Page::About => {
            l.section("配置迁移");
            l.button("导出配置", "保存完整设置到单个 JSON 文件", "导出", Act::Browse(crate::pick::Purpose::Profile(true)));
            l.button("导入配置", "校验后自动备份当前设置", "导入", Act::Browse(crate::pick::Purpose::Profile(false)));
            l.section(smooth_core::APP);
            let u = &st.update;
            let title = format!("{} {}", tr("Version"), smooth_core::DISPLAY_VERSION);
            let last = || u.looked.map_or(String::new(), |t| format!("{} {}", tr("looked at"), st.clock(minutes(t))));
            match (&u.stage, u.newer()) {
                (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                (_, Some(r)) => l.button(&title, &tr("Smooth {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
            }
            l.toggle(tr("Look for new versions"), tr("Asks GitHub a few times a day; nothing is installed by itself"), cfg.general.updates, |c| c.general.updates ^= true);
            l.button("CareyDesk", "GitHub Releases", "GitHub", Act::Url("https://github.com/xg2008/CareyDesk/releases".into()));
            l.button("Smooth", "Szymon / fursonek · GPL-3.0", "GitHub", Act::Url("https://github.com/fursonek/smooth".into()));
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
            if let Some(mut row) = l.row(tr("Remove CareyDesk"), tr("Personal data is kept by default"), 230.0) {
                let r = row.cut_right(220.0).center(220.0, 34.0);
                let label = tr("Uninstall and restore");
                l.ui.p.fill(r, 7.0, l.ui.c.bad.alpha(0.14));
                l.ui.center(label, r, 13.0, 600, l.ui.c.bad);
                l.ui.spot(r, label, 7.0, Act::Open(What::ConfirmUninstall));
            }
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| smooth_core::color::readable(smooth_core::color::rgb(c)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if !letter.is_empty() {
            let ink = if col.contrast(smooth_core::color::Color::WHITE) > col.contrast(smooth_core::color::Color::BLACK) { smooth_core::color::Color::WHITE } else { smooth_core::color::Color::BLACK };
            l.ui.center(letter, r, 11., 600, ink);
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

pub fn confirm_uninstall(ui: &mut Ui) {
    let c = ui.c;
    let mut a = ui.p.area().inset(26.0, 22.0);
    let mut head = a.cut_top(38.0);
    ui.p.icon(g::DELETE, head.cut_left(34.0), 20.0, c.bad);
    ui.text(tr("Uninstall and restore"), head, 20.0, 600, c.text);
    a.cut_top(10.0);
    for line in [tr("Quit CareyDesk and its companion tools."), tr("Restore the Windows taskbar and photo associations."), tr("Remove startup entries, shortcuts and the installation folder.")] {
        let mut row = a.cut_top(30.0);
        ui.p.circle(row.x + 8.0, row.cy(), 2.2, c.dim);
        row.cut_left(22.0);
        ui.text(line, row, 13.5, 400, c.text);
    }
    a.cut_top(13.0);
    let row = a.cut_top(46.0);
    ui.card(row);
    let mut inside = row.inset(14.0, 0.0);
    let check = inside.cut_left(18.0).center(18.0, 18.0);
    let on = ui.st.uninstall_data;
    if on {
        ui.p.fill(check, 4.0, c.accent);
        ui.p.icon(g::CHECK, check, 12.0, c.on_accent);
    } else {
        ui.p.stroke(check, 4.0, 1.5, c.dim);
    }
    inside.cut_left(12.0);
    let label = tr("Also delete personal settings, to-dos and clipboard history");
    ui.text(label, inside, 13.0, 500, c.text);
    ui.spot(row, label, 8.0, Act::ToggleUninstallData).role = Role::Toggle(on);
    let mut foot = a.cut_bottom(38.0);
    ui.button(foot.cut_left(142.0), None, tr("Cancel"), Kind::Normal, Act::Close);
    foot.cut_left(12.0);
    if ui.st.update.busy() {
        ui.center(tr("Fetching the new version"), foot, 13.0, 500, c.dim);
    } else {
        let label = tr("Confirm uninstall and restore");
        ui.p.fill(foot, 7.0, c.bad.alpha(0.17));
        ui.center(label, foot, 13.5, 600, c.bad);
        ui.spot(foot, label, 7.0, Act::ConfirmRemoval);
    }
}
