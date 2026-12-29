//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
/// Gap between two adjacent categorized icon glass boxes:
/// 4px right-pad + 4px box-gap + 4px left-pad = 12px, matching intra-box icon spacing!
pub const ICON_GAP: f32 = 4.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

fn pair_gap(a: Island, b: Island) -> f32 {
    if a.is_icon_island() && b.is_icon_island() {
        ICON_GAP
    } else {
        GAP
    }
}

fn row_spaced(items: &[Item<Island>], width: f32) -> Vec<Placed<Island>> {
    if items.is_empty() {
        return vec![];
    }
    let mut total: f32 = items.iter().map(|i| i.w).sum();
    for pair in items.windows(2) {
        total += pair_gap(pair[0].kind, pair[1].kind);
    }
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        out.push(Placed { kind: it.kind, x, w: it.w });
        x += it.w;
        if let Some(next) = items.get(idx + 1) {
            x += pair_gap(it.kind, next.kind);
        }
    }
    out
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // A deduplicated Status, an empty tray or an empty group consumes no gap.
    items.retain(|i| (!matches!(i.kind, Island::Tray | Island::Status) && !i.kind.is_desk_group()) || i.w > 0.0);
    // Overflow running apps not in any category box go in Island::Apps.
    let n = crate::careydesk::island_items(st, ctx.monitor, Island::Apps).len();
    let slot_w = st.cfg.bar.icon_size + 12.0;
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (8.0 + slot_w, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = if n == 0 { 0 } else { fit_apps(n, slot_w, least, room) };
        if n == 0 || (ctx.apps >= n.min(4) && room >= least) {
            break;
        }
        // Too tight: apps matter more than extra widgets, furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && !i.kind.is_desk_group()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    items.retain(|i| i.kind != Island::Apps || i.w > 0.0);
    let mut placed = row_spaced(&items, ctx.w);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { dock_inset(st, *ctx) + MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

fn dock_inset(st: &State, ctx: Ctx) -> f32 {
    if st.cfg.bar.edge == Edge::Top && crate::views::topbar::enabled(st, ctx.monitor) {
        crate::views::topbar::HEIGHT
    } else {
        0.0
    }
}

/// A top control stays fixed as Start or a Quick subpage changes size.
pub fn below(ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let y = from.bottom().max(crate::views::topbar::HEIGHT) + MARGIN;
    let w = size.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let h = size.1.min((ctx.h - y - MARGIN).max(1.0));
    rect((from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - MARGIN - w).max(MARGIN)), y, w, h)
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = dock_inset(st, ctx) + MARGIN + bar::pill_height(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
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
    fn default_dock_has_one_status_and_desktop_button_and_no_top_bar() {
        let (mut ctx, st) = screen(1920.0, 1080.0);
        assert!(!crate::views::topbar::enabled(&st, ctx.monitor));
        let row = islands(&st, &shared(), &mut ctx, None);
        for item in [Island::Pill, Island::Status, Island::DeskHome] {
            assert_eq!(row.iter().filter(|i| i.0 == item).count(), 1, "{item:?}");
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
            let row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(row.iter().any(|i| i.0 == Island::Status), !(enabled && island && dedup));
            assert_eq!(st.pill(), if enabled && island && route { crate::state::Pill::Idle } else { crate::state::Pill::Volume });
            assert_eq!(st.cfg.show_home_media(), !(enabled && island));
            assert_eq!(st.cfg.bar.order, order);
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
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
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, mut st) = screen(w, h);
                st.cfg.top_bar.auto_dedup_bottom_status = false;
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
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
                let row = islands(&st, &sh, &mut ctx, None);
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
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.top_bar.auto_dedup_bottom_status = false;
        st.cfg.bar.order = Island::ALL.to_vec();
        // Only running, uncategorized apps occupy the Apps island.
        st.tasks.push(smooth_core::tasks::Task { id: "test-app".into(), windows: vec![1], pinned: false });
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
