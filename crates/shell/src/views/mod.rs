//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub mod desktop_widgets;
pub(crate) mod dock_tip;
pub mod home;
pub mod launcher;
pub mod menu;
pub mod player;
pub mod quick;
pub mod settings;
pub mod switcher;
pub mod topbar;
pub mod update;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const PLAYERS: u32 = 1 << 24;
    pub const LYRICS: u32 = 1 << 25;
    pub const PLAYER_FRAME: u32 = 1 << 26;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Convert => "图片格式转换".into(),
        What::Video => if st.downloading_argus { "下载 Argus" } else { "视频下载" }.into(),
        What::Project(_) => "项目分区".into(),
        What::RenameFence(_) => "重命名分区".into(),
        What::TopBar => "菜单栏".into(),
        What::TopIsland(_) => "灵动岛".into(),
        What::TopMenu => "CareyDesk".into(),
        What::ConfirmUninstall => tr("Uninstall and restore").into(),
        What::IslandMedia => "正在播放".into(),
        What::Player { .. } => "黑胶播放器".into(),
        What::Home => "工具与剪贴板".into(),
        What::Search => "搜索".into(),
        What::Drawer => "App 抽屉".into(),
        What::DrawerEdit(_, _) => "整理应用".into(),
        What::LayoutEditor => "布置模式".into(),
        What::PowerDialog(d) => d.label().into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) | What::FenceTip(t) => t.clone(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Video | What::Project(_) | What::Convert | What::RenameFence(_) => VIEW | EDIT,
        What::TopBar => CLOCK | APPS | NET | SOUND | POWER | WEATHER | PRIVACY | VIEW,
        What::TopIsland(_) => PILL | TIMER | NOTES | SOUND | MEDIA | ICONS | VIEW | LYRICS,
        What::IslandMedia => MEDIA | ICONS | VIEW | LYRICS,
        What::Player { .. } => MEDIA | SOUND | VIEW | LYRICS | PLAYER_FRAME,
        What::Settings(Page::Player) => VIEW | EDIT | MEDIA | UPDATE,
        What::TopMenu | What::ConfirmUninstall => VIEW | UPDATE,
        What::Island(I::Pill) => PILL | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS,
        What::Island(I::Status) => CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY | LIMITS | VIEW,
        What::Island(I::DeskHome) => VIEW | APPS,
        What::Island(I::Tray) => TRAY | ICONS,
        What::Island(I::Apps) => APPS | ICONS | VIEW | LISTS | CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY | TRAY | MEDIA | LYRICS | PILL | NOTES | TIMER,
        What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::DeskAi | I::DeskChat | I::DeskWeb | I::DeskCloud | I::DeskMedia | I::DeskGames | I::DeskCustom1 | I::DeskCustom2 | I::DeskCustom3 | I::DeskCustom4) => APPS | ICONS | VIEW,
        What::Island(I::DeskWork) => APPS | ICONS | LIMITS | VIEW,
        What::Widget(I::DeskWork) => VIEW | ICONS | APPS,
        What::Widget(I::DeskAi) => ICONS | VIEW,
        What::Island(I::DeskFolders) | What::Widget(I::DeskFolders) => VIEW | ICONS,
        What::Island(I::DeskIme) | What::Widget(I::DeskIme) => VIEW,
        What::Island(I::Memory | I::Cpu | I::Disk | I::Network) => STATS,
        What::Widget(I::Memory | I::Cpu | I::Disk | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::PowerDialog(_) => VIEW | CLOCK | TIMER,
        What::DrawerEdit(_, _) | What::LayoutEditor | What::Drawer | What::Search => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(Menu::Players | Menu::Cloud | Menu::Files | Menu::InstallCatalogApp(_)) => APPS | VIEW | ICONS,
        What::Menu(Menu::Bind(_)) => APPS | VIEW,
        What::Menu(_) => VIEW,
        What::Tip(_) | What::FenceTip(_) => 0,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::TopIsland(_) => (topbar::island_key(st), String::new()),
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}{}", t.note.id, t.note.title)),
                p => format!("{p:?}"),
            },
            String::new(),
        ),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        What::Clips => ("clips".into(), format!("{:?}", st.sort)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Search => (format!("search{}", st.draft(Field::Search).is_empty()), String::new()),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Convert => crate::convert::SIZE,
        What::Video => (340., 120.),
        What::Project(p) => p.size(st),
        What::RenameFence(_) => (360.0, 148.0),
        What::TopBar => (ctx.w, topbar::HEIGHT),
        What::TopIsland(_) => {
            let r = topbar::island_rect(st, ctx.w);
            (r.w, r.h)
        }
        What::TopMenu => (274.0, 268.0 + 36.0 * (st.cfg.tools.enable_task_manager as u8 + st.cfg.tools.enable_disk_tools as u8) as f32),
        What::ConfirmUninstall => (506.0, 312.0),
        What::IslandMedia => (446.0, 252.0),
        What::Player { fullscreen: true } => (ctx.w, ctx.h),
        What::Player { fullscreen: false } => (860.0_f32.min(ctx.w - 24.0), 540.0),
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Home => home::size(st, ctx),
        What::DrawerEdit(_, _) => (360., 160.),
        What::LayoutEditor => crate::arrange::size(st, ctx),
        What::PowerDialog(d) => d.size(),
        What::Drawer => launcher::drawer_size(st, ctx),
        What::Search => launcher::size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(st, ctx),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Windows(id) => {
            let (w, h) = widgets::size(st, ctx, w);
            let tip = dock_tip::size(sh, &dock_tip::application(st, id), ctx.w - 2. * crate::layout::MARGIN);
            (w.max(tip.0), h + tip.1)
        }
        What::Widget(_) | What::Weather => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::FenceTip(t) => {
            let width = sh.measure(t, 12.5, 400, None).0.ceil().min(440.).min((ctx.w - 48.).max(1.));
            let rows = sh.filename_lines(t, 12.5, 400, width + 2.);
            (width + 26., rows.len() as f32 * 20. + 16.)
        }
        What::Tip(t) if t.contains('\n') => dock_tip::size(sh, t, ctx.w - 2. * crate::layout::MARGIN),
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

pub fn tactile(w: &What) -> bool {
    !matches!(w, What::Carried(_) | What::Island(_) | What::TopBar | What::TopIsland(_))
}

fn panel_style(ui: &mut Ui, w: &What) {
    if tactile(w) {
        ui.c = crate::tactile3d::palette(ui.st.material());
        ui.tactile = true;
    }
}
pub fn radius(w: &What, _h: f32) -> f32 {
    match w {
        What::TopBar | What::Player { fullscreen: true } => 0.0,
        What::TopIsland(smooth_core::config::IslandStyle::Notch) => topbar::NOTCH_RADIUS,
        What::TopIsland(_) => _h / 2.0,
        What::Island(_) => _h * 0.46,
        What::Menu(_) => 16.,
        What::Tip(t) if t.contains('\n') => 14.,
        What::Carried(_) => 8.0,
        What::Tip(_) => 6.0,
        What::Widget(_) | What::Weather | What::Windows(_) => 10.0,
        _ if tactile(w) => 24.,
        _ => 11.0,
    }
}

/// Views with a fixed header own their list. Other oversized panels use one
/// scrollable canvas, keeping the same coordinates for drawing and hit testing.
fn whole_page(w: &What) -> bool {
    use smooth_core::config::Island;
    matches!(
        w,
        What::Home
            | What::Project(_)
            | What::DrawerEdit(_, _)
            | What::LayoutEditor
            | What::PowerDialog(_)
            | What::Player { fullscreen: false }
            | What::Menu(_)
            | What::Windows(_)
            | What::Weather
            | What::IslandMedia
            | What::Code
            | What::Quick(Quick::Main | Quick::Power)
            | What::Widget(Island::Apps | Island::DeskIme | Island::Memory | Island::Cpu | Island::Network | Island::Disk | Island::Github | Island::ScreenTime | Island::DeskFolders | Island::DeskAi)
    )
}
pub fn draw(ui: &mut Ui, w: &What) {
    panel_style(ui, w);
    if tactile(w) {
        let r = ui.p.area().inset(0.8, 0.8);
        let q = radius(w, r.h);
        ui.p.fill_gradient(r, q, &[(0., ui.c.tint.0), (1., ui.c.tint.1)], false);
        ui.p.stroke(r, q, 1., ui.c.rim);
    }
    if whole_page(w) {
        let h = size(ui.st, ui.p.shared(), ui.ctx, w).1;
        if h > ui.p.area().h + 0.01 {
            ui.out.body = Some((ui.p.area(), h));
            return;
        }
    }
    draw_page(ui, w)
}

fn draw_page(ui: &mut Ui, w: &What) {
    match w {
        What::Convert => crate::convert::draw(ui),
        What::Video => crate::arroxy::draw(ui),
        What::Project(p) => p.draw(ui),
        What::RenameFence(_) => crate::fences::rename(ui),
        What::TopBar => topbar::draw(ui),
        What::TopIsland(_) => topbar::island(ui),
        What::TopMenu => topbar::menu(ui),
        What::ConfirmUninstall => settings::confirm_uninstall(ui),
        What::IslandMedia => topbar::media(ui),
        What::Player { fullscreen } => player::draw(ui, *fullscreen),
        What::Island(i) => bar::draw(ui, *i),
        What::Home => home::draw(ui),
        What::Drawer => launcher::drawer(ui),
        What::DrawerEdit(_, group) => crate::drawer::edit(ui, *group),
        What::LayoutEditor => crate::arrange::draw(ui),
        What::PowerDialog(d) => crate::energy::draw(ui, *d),
        What::Search => launcher::draw(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::FenceTip(t) => {
            let mut area = ui.p.area().inset(12., 8.);
            for line in ui.p.shared().filename_lines(t, 12.5, 400, area.w) {
                ui.text(&line, area.cut_top(20.), 12.5, 400, ui.c.text);
            }
        }
        What::Tip(t) if t.contains('\n') => dock_tip::draw(ui, t, ui.p.area()),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    panel_style(ui, w);
    if whole_page(w) {
        return draw_page(ui, w);
    }
    match w {
        What::Drawer => launcher::body(ui),
        What::Search => launcher::search_body(ui),
        What::Clips => clips::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playing_and_paused_tracks_leave_tools_unchanged() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { w: 2560.0, h: 1600.0, monitor: 1, apps: 1 };
        st.cfg.home.media = false;
        let bottom_only = home::size(&st, ctx).1;
        st.cfg.home.media = true;
        let idle_player = home::size(&st, ctx).1;
        assert_eq!(idle_player, bottom_only);
        st.cfg.top_bar.enabled = true;
        let with_island = home::size(&st, ctx).1;
        assert_eq!(with_island, bottom_only);
        for playing in [true, false] {
            st.track = Some(smooth_platform::media::Track {
                rate: 1.,
                stopped: false,
                app: "汽水音乐".into(),
                title: "Test".into(),
                artist: String::new(),
                cover: None,
                playing,
                position: 30.0,
                duration: 180.0,
                at: std::time::Instant::now(),
                can_next: true,
                can_prev: true,
                can_seek: true,
                sources: 1,
            });
            for enabled in [true, false] {
                st.cfg.home.media = enabled;
                assert_eq!(st.pill(), Pill::Idle);
                st.cfg.top_bar.enabled = false;
                st.cfg.top_bar.island_enabled = true;
                assert_eq!(home::size(&st, ctx).1, if enabled { idle_player } else { bottom_only });
                st.cfg.top_bar.enabled = true;
                assert_eq!(home::size(&st, ctx).1, with_island);
                st.cfg.top_bar.island_enabled = false;
                assert_eq!(home::size(&st, ctx).1, with_island);
            }
        }
        assert_ne!(topics(&What::Home) & topic::MEDIA, 0);
    }

    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }
}
