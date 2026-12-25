//! A view grows out of what was clicked to open it, and shrinks back into it when it is closed.
//!
//! What can be opened says where it is in every frame with [`place`]. A change of view is announced
//! with [`open`] or [`close`] in the last frame of the old view, whose picture is then kept.

use std::cell::RefCell;

use egui::{Context, Id, Rect};
use rustc_hash::FxHashMap;

use super::motion::{self, Motion, SpringSpec};
use crate::engine::zoom::{self, Zoom};

/// Like opening an app on a phone: quick away, soft at the end, hardly past it.
const SPRING: SpringSpec = SpringSpec::new(0.44, 0.08);
/// How long to wait for a notebook that is still being read.
const PATIENCE: f64 = 8.0;

#[derive(Clone, Copy)]
enum Small {
    At(Option<Rect>),
    /// Wherever this is said to be when the time comes.
    Thing(Id),
}

#[derive(Clone, Copy)]
struct Change {
    small: Small,
    region: Rect,
    opening: bool,
    since: f64,
    /// It starts with the next frame. Otherwise it waits for [`arrived`].
    ready: bool,
}

#[derive(Default)]
struct State {
    places: FxHashMap<Id, (Rect, u64)>,
    next: Option<Change>,
    kept: bool,
    running: Option<(Change, Motion)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// What a notebook opens from.
pub fn notebook(id: uuid::Uuid) -> Id {
    Id::unique(("zoom notebook", id))
}

/// Says where something is that a view can grow out of.
pub fn place(ctx: &Context, thing: Id, rect: Rect) {
    let pass = ctx.cumulative_pass_nr();
    STATE.with_borrow_mut(|s| s.places.insert(thing, (rect, pass)));
}

/// The view that shows in `region` from the next frame on grows out of `thing`.
pub fn open(ctx: &Context, thing: Id, region: Rect) {
    announce(ctx, Small::At(find(thing)), region, true, true);
}

/// Where something was last seen.
pub fn find(thing: Id) -> Option<Rect> {
    STATE.with_borrow(|s| s.places.get(&thing).map(|p| p.0))
}

/// Like [`open`], when it is not known yet how long it takes. [`arrived`] starts it.
pub fn open_when_it_arrives(ctx: &Context, small: Rect, region: Rect) {
    announce(ctx, Small::At(Some(small)), region, true, false);
}

/// What shows in `region` now shrinks into `thing`, which is in the next view.
pub fn close(ctx: &Context, thing: Id, region: Rect) {
    announce(ctx, Small::Thing(thing), region, false, true);
}

fn announce(ctx: &Context, small: Small, region: Rect, opening: bool, ready: bool) {
    if motion::reduced(ctx) || crate::perf::is_low_power() {
        return;
    }
    let since = ctx.input(|i| i.time);
    let next = Change {
        small,
        region,
        opening,
        since,
        ready,
    };
    STATE.with_borrow_mut(|s| {
        s.next = Some(next);
        s.kept = false;
        s.running = None;
    });
}

/// What was waited for shows from this frame on.
pub fn arrived() {
    STATE.with_borrow_mut(|s| {
        if let Some(next) = &mut s.next {
            next.ready = true;
        }
    });
}

/// The view does not change after all.
pub fn cancel() {
    STATE.with_borrow_mut(|s| s.next = None);
}

/// Is called at the start of a frame, before any view.
pub fn begin_frame() {
    STATE.with_borrow_mut(|s| {
        if s.kept && s.next.is_some_and(|n| n.ready) {
            s.running = s
                .next
                .take()
                .map(|n| (n, Motion::at(if n.opening { 0.0 } else { 1.0 })));
        }
    });
}

/// Is called at the end of a frame, after all views.
pub fn end_frame(ctx: &Context) {
    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("zoom"));
    let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(1.0 / 40.0)));
    let pass = ctx.cumulative_pass_nr();
    let shape = STATE.with_borrow_mut(|s| {
        s.places.retain(|_, p| p.1 + 2 > pass);
        if let Some(next) = s.next {
            if now - next.since > PATIENCE {
                s.next = None;
                return Some(zoom::forget(screen));
            }
            s.kept = true;
            return Some(zoom::keep(screen));
        }
        let (change, motion) = s.running.as_mut()?;
        let goal = f32::from(change.opening);
        let shown = motion.x;
        motion.step(goal, SPRING, dt);
        if motion.settled(goal) {
            s.running = None;
            return Some(zoom::forget(screen));
        }
        let found = match change.small {
            Small::At(rect) => rect,
            Small::Thing(thing) => s.places.get(&thing).map(|p| p.0),
        };
        let found = found.filter(|r| r.is_positive() && change.region.contains(r.center()));
        Some(zoom::draw(at(change, found, shown), screen))
    });
    if let Some(shape) = shape {
        ctx.layer_painter(layer).add(shape);
        ctx.request_repaint();
    }
}

fn at(change: &Change, small: Option<Rect>, open: f32) -> Zoom {
    let region = change.region;
    // With nothing to shrink into, it fades while it steps back a little.
    let place = small.unwrap_or_else(|| region.scale_from_center(0.88));
    let round = if small.is_some() { 14.0 } else { 20.0 };
    Zoom {
        region,
        small: place,
        now: place.lerp_towards(&region, open),
        // The corners get straight only at the very end.
        radius: round * (1.0 - open.clamp(0.0, 1.0).powi(6)),
        open: open.clamp(0.0, 1.0),
        seen: if small.is_some() {
            1.0
        } else {
            (open * 1.4 - 0.2).clamp(0.0, 1.0)
        },
        opening: change.opening,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, pos2, vec2};

    #[test]
    fn it_starts_at_the_card_and_ends_as_the_window() {
        let region = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let small = Rect::from_min_size(pos2(100.0, 200.0), vec2(120.0, 160.0));
        let small_place = Small::At(Some(small));
        let change = Change {
            small: small_place,
            region,
            opening: true,
            since: 0.0,
            ready: true,
        };
        assert_eq!(at(&change, Some(small), 0.0).now, small);
        let end = at(&change, Some(small), 1.0);
        assert_eq!((end.now, end.radius), (region, 0.0));
        assert_eq!(at(&change, None, 0.0).seen, 0.0);
    }

    #[test]
    fn it_runs_after_the_old_view_was_kept_and_then_stops() {
        let ctx = Context::default();
        let region = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let mut time = 0.0;
        let mut frame = |first: bool| {
            time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(region),
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                begin_frame();
                if first {
                    open_when_it_arrives(
                        ui.ctx(),
                        Rect::from_min_size(Pos2::ZERO, vec2(90.0, 90.0)),
                        region,
                    );
                }
                end_frame(ui.ctx());
            });
            out.textures_delta.clear();
            STATE.with_borrow(|s| (s.next.is_some(), s.running.is_some()))
        };
        assert_eq!(frame(true), (true, false));
        assert_eq!(frame(false), (true, false));
        arrived();
        assert_eq!(frame(false), (false, true));
        let ends = (0..200).position(|_| !frame(false).1).unwrap();
        assert!((20..90).contains(&ends), "{ends}");
    }
}
