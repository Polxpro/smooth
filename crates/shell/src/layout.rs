//! Where the islands of one screen go.
use crate::state::{Pill, State};
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;
/// A notification sits centred at the top, just below where a window's close button is
/// (a title bar is about 32 units tall), clear of the title bar but in the same line of sight.
pub const TOAST_TOP: f32 = 44.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    // A notification is its own glass top-centre (see `toast`): the row,
    // music pill included, never moves or morphs for it.
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // Like the Windows bar: weather and music on the left, apps in the middle,
    // tray, quick settings and the clock on the right. Other widgets sit with
    // the music; the desktop button keeps its corner.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let zone = |i: Island| match i {
        Island::Apps => 1,
        Island::Tray | Island::Status | Island::Clock => 2,
        _ => 0,
    };
    let rank = |i: Island| match i {
        Island::Weather => 0,
        Island::Pill => 1,
        Island::Tray => 0,
        Island::Status => 1,
        Island::Clock => 2,
        _ => 2,
    };
    items.sort_by_key(|i| (zone(i.kind), rank(i.kind)));
    let width_of = |z: u8| items.iter().filter(|i| zone(i.kind) == z).map(|i| i.w + GAP).sum::<f32>() - GAP;
    let (left_w, right_w) = (width_of(0).max(0.0), width_of(2).max(0.0));
    let mut placed: Vec<Placed<Island>> = Vec::with_capacity(items.len());
    let corner_w = corner.as_ref().map_or(0.0, |c| c.w + GAP);
    let (mut lx, mut rx) = (MARGIN, ctx.w - MARGIN - corner_w - right_w);
    for i in &items {
        let x = match zone(i.kind) {
            0 => {
                let x = lx;
                lx += i.w + GAP;
                x
            }
            2 => {
                let x = rx;
                rx += i.w + GAP;
                x
            }
            _ => {
                // Centred on the screen, unless a side needs the room.
                let lo = if left_w > 0.0 { MARGIN + left_w + GAP } else { MARGIN };
                let hi = (ctx.w - MARGIN - corner_w - right_w - GAP - i.w).max(lo);
                ((ctx.w - i.w) / 2.0).round().clamp(lo, hi)
            }
        };
        placed.push(Placed { kind: i.kind, x, w: i.w });
    }
    let corner = corner.filter(|c| rx - GAP <= c.x + 1.0);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let _ = (order, mid);
        let hold = match i {
            Island::Tray | Island::Status | Island::Clock => 1.0,
            Island::Apps => 0.5,
            _ => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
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

/// A notification: top-centre, below the close button, its own glass.
pub fn toast(ctx: Ctx, size: (f32, f32)) -> Rect {
    top_center(ctx, size)
}
fn top_center(ctx: Ctx, size: (f32, f32)) -> Rect {
    let w = size.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let x = ((ctx.w - w) / 2.0).round().clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    rect(x, TOAST_TOP.min((ctx.h - size.1 - MARGIN).max(MARGIN)), w, size.1)
}

/// The calendar panel: tall at the right, top to bottom like Windows 10,
/// clear of the bar at whichever edge it lives.
pub fn calendar_panel(st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    let w = size.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let (top, bottom) = if st.cfg.bar.edge == Edge::Bottom {
        (MARGIN, ctx.h - MARGIN - bar::PILL_H - GAP)
    } else {
        (MARGIN + bar::PILL_H + GAP, ctx.h - MARGIN)
    };
    rect(ctx.w - MARGIN - w, top, w, (bottom - top).max(1.0))
}

/// Volume, master or one app's: top-centre, in the same place as notifications.
/// It is its own piece of glass, so the pill in the row — music and its play
/// button included — stays exactly where and what it was.
pub fn app_volume(_st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    top_center(ctx, size)
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st) + gap;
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
/// The app launcher: centred across the screen, standing just above the bar
/// (just below it when the bar is at the top), never in the screen's middle.
pub fn launcher(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st) + gap;
    let w = s.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = s.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = ((ctx.w - w) / 2.0).round().clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}
/// Centred on the screen, a touch above the true middle, never off it.
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    let x = ((ctx.w - s.0) / 2.0).round().clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let y = ((ctx.h - s.1) / 2.0 - 12.0).round().clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN));
    rect(x, y, s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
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
    fn a_notification_sits_top_centre_below_the_close_button() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let note = smooth_platform::notify::Note { id: 1, app: "Chat".into(), aumid: String::new(), title: "Hello".into(), body: "Are you there?".into(), at: 0, face: None, link: None };
        // The row is exactly as it was: the music pill never morphs or moves.
        let before = islands(&st, &sh, &mut ctx, None);
        st.toast = Some(crate::state::Toast { note, until: std::time::Instant::now() + std::time::Duration::from_secs(6), to: crate::state::To::Sender });
        assert_eq!(islands(&st, &sh, &mut ctx, None), before);
        let t = toast(ctx, bar::toast_size(&st, &sh));
        assert_eq!(t.y, TOAST_TOP);
        assert!((t.cx() - 960.0).abs() <= 0.5, "centred on the screen: {t:?}");
    }

    #[test]
    fn volume_is_top_centre_where_notifications_are_and_moves_nothing() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.volume_app = Some(("Spotify".into(), "spotify.exe".into()));
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        // The whole row, pill included, is exactly as it was: music stays put.
        assert_eq!(islands(&st, &sh, &mut ctx, None), before);
        let size = bar::app_volume_size(&st, &sh);
        let v = app_volume(&st, ctx, size);
        assert_eq!(v.cx(), 960.0, "centred on the screen: {v:?}");
        assert_eq!(v.y, TOAST_TOP, "same place as a notification: {v:?}");
        // The same place whatever app it is, and on a narrower screen too.
        st.volume_app = Some(("A very long application name".into(), "long.exe".into()));
        assert_eq!(app_volume(&st, ctx, bar::app_volume_size(&st, &sh)), v);
        let narrow = app_volume(&st, screen(1366.0, 768.0).0, size);
        assert_eq!(narrow.cx(), 683.0);
        assert_eq!(narrow.y, TOAST_TOP);
    }

    #[test]
    fn the_bar_is_laid_out_like_windows() {
        let sh = shared();
        let (mut ctx, st) = screen(2560.0, 1440.0);
        let v = islands(&st, &sh, &mut ctx, None);
        let at = |i: Island| v.iter().find(|x| x.0 == i).unwrap().1;
        // Weather and music left, apps centred, settings and clock right.
        assert_eq!(at(Island::Weather).x, MARGIN);
        assert!(at(Island::Pill).x > at(Island::Weather).right());
        assert!((at(Island::Apps).cx() - 1280.0).abs() <= 1.0, "{:?}", at(Island::Apps));
        assert!(at(Island::Status).x > at(Island::Apps).right());
        assert_eq!(at(Island::Clock).right(), 2560.0 - MARGIN);
        assert!(at(Island::Status).right() < at(Island::Clock).x);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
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
    fn the_app_launcher_stands_centred_just_above_the_bar() {
        // Start (640 wide) and search (800 wide) share the same centred place,
        // hard against the bar rather than in the middle of the screen.
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0)] {
            for edge in [Edge::Bottom, Edge::Top] {
                let (ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = edge;
                st.cfg.bar.magnify = false;
                for size in [(640.0, 615.0), (800.0, 478.0)] {
                    let r = launcher(&st, ctx, size);
                    assert_eq!(r.cx(), w / 2.0, "centred horizontally: {r:?} on {w}x{h}");
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN);
                    match edge {
                        Edge::Bottom => assert_eq!(r.bottom(), h - MARGIN - bar::pill_height(&st) - 10.0),
                        Edge::Top => assert_eq!(r.y, MARGIN + bar::pill_height(&st) + 10.0),
                    }
                }
            }
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after.len(), before.len(), "the others stay, shifted left of the corner");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            assert!(v.iter().all(|(_, r)| r.x >= MARGIN && r.right() <= w - MARGIN + 1.0), "{v:?} on {w}");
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
