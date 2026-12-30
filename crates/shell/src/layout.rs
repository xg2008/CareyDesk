//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::{rect, Rect};

pub const MARGIN: f32 = 8.0;
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0;
const GAP: f32 = 10.0;

/// One carrier for all three zones. Reserve an overflow button only if needed.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx) -> Vec<(Island, Rect)> {
    let count = bar::tasks(st, ctx.monitor).len();
    ctx.apps = count.min((ctx.w / (bar::icon_width(st) + 12.0)) as usize);
    let available = (ctx.w - MARGIN * 2.0).clamp(1.0, 1920.0);
    let mut w = bar::size(st, sh, *ctx, Island::Apps).0;
    if w > available && ctx.apps > 0 {
        let extra = if ctx.apps == count { 32.0 } else { 0.0 };
        ctx.apps = ctx.apps.saturating_sub(((w - available + extra) / (bar::icon_width(st) + 12.0)).ceil() as usize);
        w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    while w > available && ctx.apps > 0 {
        ctx.apps -= 1;
        w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let w = w.min(available);
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - MARGIN - bar::PILL_H } else { dock_inset(st, *ctx) + MARGIN };
    vec![(Island::Apps, rect(((ctx.w - w) / 2.0).round(), y, w, bar::PILL_H))]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Popup {
    pub rect: Rect,
    pub scrollable: bool,
}

/// Coordinates are logical monitor pixels. The trigger extends to the upper dock edge.
pub fn anchor_popup_centered(trigger_rect: Rect, popup_size: (f32, f32), work_area: Rect) -> Popup {
    let (width, content_h) = popup_size;
    let bottom = trigger_rect.y.min(work_area.bottom()) - GAP;
    let max_h = (bottom - work_area.y - MARGIN).max(1.0);
    let h = content_h.min(max_h);
    let w = width.min((work_area.w - MARGIN * 2.0).max(1.0));
    let left = work_area.x + MARGIN;
    let x = (trigger_rect.cx() - w * 0.5).clamp(left, (work_area.right() - w - MARGIN).max(left));
    Popup { rect: rect(x, bottom - h, w, h), scrollable: content_h > max_h }
}

fn dock_inset(st: &State, ctx: Ctx) -> f32 {
    if st.cfg.bar.edge == Edge::Top && crate::views::topbar::enabled(st, ctx.monitor) {
        crate::views::topbar::HEIGHT
    } else {
        0.0
    }
}

/// A top control stays fixed as search or a Quick subpage changes size.
pub fn below(ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let y = from.bottom().max(crate::views::topbar::HEIGHT) + MARGIN;
    let w = size.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let h = size.1.min((ctx.h - y - MARGIN).max(1.0));
    rect((from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - MARGIN - w).max(MARGIN)), y, w, h)
}

pub fn popover(st: &State, ctx: Ctx, mut from: Rect, size: (f32, f32)) -> Rect {
    if st.cfg.bar.edge == Edge::Top {
        from.h = dock_inset(st, ctx) + GAP + bar::PILL_H - from.y;
        return below(ctx, from, size);
    }
    from.y = ctx.h - MARGIN - bar::PILL_H;
    let top = if crate::views::topbar::enabled(st, ctx.monitor) { crate::views::topbar::HEIGHT } else { 0.0 };
    anchor_popup_centered(from, size, rect(0.0, top, ctx.w, ctx.h - top)).rect
}

/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return popover(st, ctx, rect(x, y, 0.0, 0.0), s);
    }
    let s = (s.0.min(ctx.w - 2.0 * MARGIN), s.1.min(ctx.h - 2.0 * MARGIN));
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn within(mut r: Rect, work: Rect) -> Rect {
    r.w = r.w.min(work.w);
    r.h = r.h.min(work.h);
    r.x = r.x.clamp(work.x, (work.right() - r.w).max(work.x));
    r.y = r.y.clamp(work.y, (work.bottom() - r.h).max(work.y));
    r
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn top_popovers_stay_below_the_button_and_inside_small_screens() {
        let (ctx, _) = screen(540.0, 600.0);
        for x in [0.0, 250.0, 500.0] {
            let from = rect(x, 4.0, 40.0, 28.0);
            for size in [(240.0, 200.0), (800.0, 740.0)] {
                let r = below(ctx, from, size);
                assert_eq!(r.y, from.bottom() + MARGIN);
                assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h - MARGIN);
                if x == 250.0 {
                    assert_eq!(r.cx(), from.cx());
                }
            }
        }
    }

    #[test]
    fn multi_aspect_carrier_and_offset_work_area() {
        let sh = shared();
        for (w, h) in [(5120, 1440), (3440, 1440), (2560, 1600), (2160, 3840), (3840, 2160), (1080, 1920)] {
            for scale in [1., 2., 3.] {
                let (mut ctx, mut st) = screen(w as f32 / scale, h as f32 / scale);
                st.tasks = (0..64).map(|i| smooth_core::tasks::Task { id: i.to_string(), windows: vec![i], pinned: false }).collect();
                let r = islands(&st, &sh, &mut ctx)[0].1;
                assert!((r.cx() - ctx.w / 2.).abs() <= 0.51 && r.w <= 1920. && r.x >= 7.);
                assert!(bar::size(&st, &sh, ctx, Island::Apps).0 <= r.w);
                let work = rect(34., 40., ctx.w - 34., ctx.h - 110.);
                let p = within(rect(-30., -60., 900., 768.), work);
                assert!(p.x >= 34. && p.y >= 40. && p.right() <= work.right() + 0.01 && p.bottom() <= work.bottom() + 0.01);
            }
        }
    }
    #[test]
    fn single_carrier_and_pinned_before_running() {
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for i in 0..60 {
            st.tasks.push(smooth_core::tasks::Task { id: i.to_string(), windows: vec![i], pinned: i % 2 == 1 });
        }
        let tasks = bar::tasks(&st, ctx.monitor);
        assert!(tasks[..30].iter().all(|t| t.pinned));
        assert!(tasks[30..].iter().all(|t| !t.pinned));
        let row = islands(&st, &shared(), &mut ctx);
        assert_eq!(row.len(), 1);
        assert!(ctx.apps < tasks.len() && ctx.apps > 0);
    }

    #[test]
    fn centered_popup_grows_up_until_screen_is_full() {
        let area = rect(-120.0, 32.0, 1200.0, 800.0);
        for (center, expected) in [(-110.0, 38.0), (460.0, 460.0), (1078.0, 922.0)] {
            let button = rect(center - 16.0, 760.0, 32.0, 54.0);
            for h in [90.0f32, 710.0, 711.0, 1500.0] {
                let p = anchor_popup_centered(button, (300.0, h), area);
                assert_eq!(p.rect.cx(), expected);
                assert_eq!(p.rect.bottom(), button.y - GAP);
                assert_eq!(p.rect.h, h.min(710.0));
                assert_eq!(p.scrollable, h > 710.0);
            }
        }
    }

    #[test]
    fn status_and_alerts_return_without_rewriting_the_dock() {
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let sh = shared();
        let order = st.cfg.bar.order.clone();
        st.cfg.home.media = true;
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        for (enabled, island, dedup, route) in [(true, true, true, true), (true, false, true, true), (true, true, false, false), (false, true, true, true)] {
            let top = &mut st.cfg.top_bar;
            (top.enabled, top.island_enabled, top.auto_dedup_bottom_status, top.route_alerts_to_island) = (enabled, island, dedup, route);
            let _ = islands(&st, &sh, &mut ctx);
            assert!(bar::size(&st, &sh, ctx, Island::Status).0 > 0.0);
            assert_eq!(st.pill(), if enabled && island && route { crate::state::Pill::Idle } else { crate::state::Pill::Volume });
            assert_eq!(st.cfg.show_home_media(), !(enabled && island));
            assert_eq!(st.cfg.bar.order, order);
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx);
        assert!(shown[0].1.w > original[0].1.w);
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn panels_never_move_the_carrier() {
        let sh = shared();
        for w in [800.0, 1080.0, 1366.0, 1920.0] {
            let (mut ctx, st) = screen(w, 900.0);
            let row = islands(&st, &sh, &mut ctx);
            let bar = row[0].1;
            assert!(bar.x >= MARGIN && bar.right() <= w - MARGIN);
            for h in [96.0, 700.0, 1300.0] {
                let popup = popover(&st, ctx, bar, (400.0, h));
                assert_eq!(popup.bottom(), bar.y - GAP);
                assert_eq!(islands(&st, &sh, &mut ctx), row);
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn overflow_preserves_trigger_space() {
        let sh = shared();
        let (mut ctx, mut st) = screen(800.0, 600.0);
        st.tasks.push(smooth_core::tasks::Task { id: "test-app".into(), windows: vec![1], pinned: false });
        let row = islands(&st, &sh, &mut ctx);
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].1.w, bar::size(&st, &sh, ctx, Island::Apps).0);
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = popover(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
