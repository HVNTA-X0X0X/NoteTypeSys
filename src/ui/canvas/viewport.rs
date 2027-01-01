//! Canvas submodule (split from the former canvas_view.rs).

use super::*;

/// Resolve this frame's raw pen / touch / mouse events once, before any widget consumes them.
pub(super) fn pump_input(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::engine::input::{EventMeta, event_time, second_stroke};
    use std::cell::RefCell;

    stroke_cache_begin_frame();
    crate::engine::ink_chunks::begin_frame();
    app.ink_cache.begin_frame();

    thread_local! {
        static HELD: RefCell<Vec<(egui::Event, EventMeta)>> = const { RefCell::new(Vec::new()) };
        static PUMP_SCRATCH: RefCell<(Vec<egui::Event>, Vec<EventMeta>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    }

    let (time, dt) = PUMP_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let (ref mut events, ref mut meta) = *guard;
        events.clear();
        meta.clear();
        let (time, dt) = ctx.input(|i| {
            events.extend_from_slice(&i.raw.events);
            (i.time, i.unstable_dt)
        });
        meta.resize(events.len(), EventMeta::default());

        if app.pen_input.session.native_seen {
            for p in &app.pen_input.points {
                app.pen_input.session.native_pen_ids.insert(p.id as u64);
            }
            let pen_active = app.pen_input.session.in_range || app.pen_input.session.in_contact;
            let mut w = 0usize;
            for r in 0..events.len() {
                if !crate::engine::pen::is_pen_duplicate(
                    &events[r],
                    &app.pen_input.session.native_pen_ids,
                    pen_active,
                ) {
                    if w != r {
                        events.swap(w, r);
                        meta.swap(w, r);
                    }
                    w += 1;
                }
            }
            events.truncate(w);
            meta.truncate(w);
            let (native, hover_t) = crate::engine::pen::points_to_events(&app.pen_input.points);
            if let Some(t) = hover_t {
                app.input.note_pen_presence(t);
            }
            for (ev, m) in native {
                events.push(ev);
                meta.push(m);
            }
        }
        // Two strokes in one slow frame: the second one follows right away in the next frame.
        HELD.with_borrow_mut(|held| {
            let count = events.len();
            for (i, m) in meta.iter_mut().enumerate() {
                m.t.get_or_insert_with(|| event_time(time, dt, i, count));
            }
            if !held.is_empty() {
                let (first, when): (Vec<_>, Vec<_>) = held.drain(..).unzip();
                events.splice(0..0, first);
                meta.splice(0..0, when);
            }
            if let Some(at) = second_stroke(events) {
                held.extend(events.drain(at..).zip(meta.drain(at..)));
                ctx.request_repaint();
            }
        });
        (time, dt)
    });

    let area = ctx.content_rect();
    let sens = app.tools.palm_sensitivity.min(2);
    let palm_radius_mm = match sens {
        0 => 14.0,
        2 => 32.0,
        _ => 22.0,
    };
    let palm_min_mm = match sens {
        0 => 18.0,
        2 => 13.5,
        _ => 16.0,
    };
    let base_window = app.tools.palm_window_s.clamp(0.0, 2.0) as f64;
    let effective_window = match sens {
        0 => (base_window * 0.65).max(0.15),
        2 => (base_window * 1.45).min(2.0),
        _ => base_window,
    };
    let mut cfg = InputConfig {
        finger_draws: !app.tools.strict_palm_rejection,
        palm_window_s: effective_window,
        finger_pans: app.tools.finger_pans,
        pan_hysteresis_px: match sens {
            0 => 4.0,
            2 => 14.0,
            _ => 8.0,
        },
        palm: app.pen_input.session.cfg.palm,
        pen_in_range: app.pen_input.session.in_range,
        pen_in_contact: app.pen_input.session.in_contact,
        contact_mm: crate::engine::pen_native::touch_contact_mm,
        contact_info: crate::engine::pen_native::touch_contact_info,
        pen_pos: app.pen_input.session.pos,
        pen_tilt_deg: app.pen_input.session.telemetry.tilt_deg,
        writing_hand: app.tools.writing_hand,
        palm_sensitivity: sens,
        palm_radius_mm,
    };
    if !app.pen_input.session.native_seen {
        cfg.pen_in_range = false;
        cfg.pen_in_contact = false;
        cfg.pen_pos = None;
    }
    let palm_mode_u8 = match cfg.palm {
        crate::engine::pen::PalmMode::Off => 0,
        crate::engine::pen::PalmMode::Contact => 1,
        crate::engine::pen::PalmMode::Strict => 2,
    };
    crate::engine::pen_native::sync_palm_guard(
        palm_mode_u8,
        cfg.pen_in_range,
        cfg.pen_in_contact,
        palm_min_mm,
    );
    let hit_ok = |p: Pos2| -> bool {
        area.contains(p)
            && ctx
                .layer_id_at(p)
                .map(|l| l.order == egui::Order::Background)
                .unwrap_or(true)
    };
    let out = PUMP_SCRATCH.with(|cell| {
        let guard = cell.borrow();
        app.input
            .process_with_meta(&guard.0, &guard.1, time, dt, cfg, &hit_ok)
    });
    if out.gesture.is_some() || out.animating {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
    let taps = out.tap_fingers;
    app.frame_input = out;
    if app.tools.tap_gestures && !app.input.is_multi_touch() {
        match taps {
            2 => perform_undo(app),
            3 => perform_redo(app),
            4 => {
                app.tools.canvas_focus_mode = !app.tools.canvas_focus_mode;
                let on = app.tools.canvas_focus_mode;
                app.notify(if on {
                    crate::i18n::say("Focus Mode ON (4-finger tap or Esc to exit)")
                } else {
                    crate::i18n::say("Focus Mode OFF")
                });
            }
            _ => {}
        }
    }
}

/// Zoom keeping the screen point `anchor` fixed (pinch centre / cursor).
pub(super) fn zoom_about(
    doc: &mut crate::ui::state::OpenDocument,
    factor: f32,
    anchor: Pos2,
    viewport: Rect,
    top_margin: f32,
) {
    zoom_about_ex(doc, factor, anchor, viewport, top_margin, false);
}

/// Sum of fixed non-scaling `PAGE_GAP_PX` offsets above the page row under `anchor_y`.
fn row_gap_y_at(
    doc: &crate::ui::state::OpenDocument,
    anchor_y: f32,
    viewport: Rect,
    top_margin: f32,
) -> f32 {
    if doc.notebook.scroll_direction != ScrollDirection::Vertical
        || doc.notebook.kind == DocumentKind::Whiteboard
        || doc.virtual_layout.rows.is_empty()
    {
        return 0.0;
    }
    let content_y = anchor_y - (viewport.top() + top_margin + doc.pan_y);
    let idx = doc
        .virtual_layout
        .rows
        .partition_point(|r| r.y_bottom < content_y)
        .min(doc.virtual_layout.rows.len() - 1);
    idx as f32 * PAGE_GAP_PX
}

/// Zoom keeping `anchor` (mouse cursor or pinch midpoint) pixel-locked in screen space.
pub(super) fn zoom_about_ex(
    doc: &mut crate::ui::state::OpenDocument,
    factor: f32,
    anchor: Pos2,
    viewport: Rect,
    top_margin: f32,
    soft: bool,
) {
    const LO: f32 = 0.25;
    const HI: f32 = 8.0;
    let old = doc.zoom;
    if !old.is_finite() || old <= 0.0 || !factor.is_finite() || factor <= 0.0 {
        return;
    }
    let new = if soft {
        let beyond = if factor > 1.0 && old >= HI {
            old / HI
        } else if factor < 1.0 && old <= LO {
            LO / old
        } else {
            1.0
        };
        let f = if beyond > 1.0 {
            1.0 + (factor - 1.0) / (1.0 + (beyond - 1.0) * 6.0 + 2.0)
        } else {
            factor
        };
        (old * f).clamp(LO * 0.7, HI * 1.35)
    } else {
        (old * factor).clamp(LO, HI)
    };
    let r = new / old;
    let ox = viewport.center().x;
    let oy = viewport.top() + top_margin + row_gap_y_at(doc, anchor.y, viewport, top_margin);
    doc.pan_x = (anchor.x - ox) - r * ((anchor.x - ox) - doc.pan_x);
    doc.pan_y = (anchor.y - oy) - r * ((anchor.y - oy) - doc.pan_y);
    doc.zoom = new;
}

/// After a pinch ends beyond the limits, a critically-damped spring (velocity carried across
/// frames, interruptible by the next pinch) eases the zoom back to 25%..800%.
pub(super) fn settle_zoom(
    ctx: &egui::Context,
    doc: &mut crate::ui::state::OpenDocument,
    viewport: Rect,
    top_margin: f32,
) {
    if !doc.zoom.is_finite() || doc.zoom <= 0.0 {
        doc.zoom = 1.0;
    }
    let target = doc.zoom.clamp(0.25, 8.0);
    let key = egui::Id::unique(("zoom_spring", doc.notebook.id));
    if (doc.zoom - target).abs() < 1e-3 {
        ctx.data_mut(|d| d.remove::<crate::ui::motion::Spring>(key));
        return;
    }
    let mut sp: crate::ui::motion::Spring =
        ctx.data(|d| d.get_temp(key))
            .unwrap_or(crate::ui::motion::Spring {
                value: doc.zoom,
                velocity: 0.0,
            });
    let is_reduced = crate::ui::motion::reduced(ctx);
    if is_reduced {
        sp = crate::ui::motion::Spring::new(target);
    } else {
        sp.step(target, 0.32, 1.0, ctx.input(|i| i.stable_dt).min(0.05));
    }
    let new = if (sp.value - target).abs() < 1e-3 {
        target
    } else {
        sp.value
    };
    let factor = new / doc.zoom;
    zoom_about_ex(doc, factor, viewport.center(), viewport, top_margin, false);
    doc.zoom = new;
    if is_reduced {
        ctx.data_mut(|d| d.remove::<crate::ui::motion::Spring>(key));
    } else {
        ctx.data_mut(|d| d.insert_temp(key, sp));
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
}

/// Scroll limits for a document (screen px of pan), from the previous frame's layout.
#[derive(Clone, Copy)]
pub(super) struct PanBounds {
    pub x: f32,
    pub y_lo: f32,
    pub y_hi: f32,
}

/// The vertical scroll limits last published for `doc`: (lowest pan_y, highest pan_y).
pub(super) fn scroll_limits(
    ctx: &egui::Context,
    doc: &crate::ui::state::OpenDocument,
) -> Option<(f32, f32)> {
    ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc)))
        .map(|b| (b.y_lo, b.y_hi))
}

fn bounds_key(doc: &crate::ui::state::OpenDocument) -> egui::Id {
    egui::Id::unique(("pan_bounds", doc.notebook.id))
}

/// The furthest that anything can be pulled past its edge.
const RUBBER: f32 = 110.0;

/// Pan with a rubber band: inside the limits it is 1:1, beyond them each extra pixel moves less
/// (the further past, the stiffer). Whiteboards are unbounded.
pub(super) fn apply_pan(
    ctx: &egui::Context,
    doc: &mut crate::ui::state::OpenDocument,
    dx: f32,
    dy: f32,
) {
    let b: Option<PanBounds> = ctx.data(|d| d.get_temp(bounds_key(doc)));
    let Some(b) = b else {
        doc.pan_x += dx;
        doc.pan_y += dy;
        return;
    };
    // Rubber band with a hard asymptote: overshoot o = R * (1 - e^(-raw / R)). The pixels the
    // finger has travelled past the edge ("raw") are recovered from the current overshoot, so the
    // content always moves less than the finger and never passes R, however hard you push.
    let resist = |pos: f32, delta: f32, lo: f32, hi: f32| -> f32 {
        let over_now = if pos > hi {
            pos - hi
        } else if pos < lo {
            lo - pos
        } else {
            0.0
        };
        let (edge, dir) = if pos > hi || (pos >= lo && pos + delta > hi) {
            (hi, 1.0f32)
        } else if pos < lo || pos + delta < lo {
            (lo, -1.0f32)
        } else {
            return pos + delta;
        };
        // signed overshoot toward `dir`; delta along dir
        let along = delta * dir;
        let raw_now = if over_now > 0.0 {
            -RUBBER * (1.0 - (over_now / RUBBER).min(0.999)).ln()
        } else {
            0.0
        };
        // pixels already used up to reach the edge from inside count fully
        let from_inside = if over_now <= 0.0 {
            ((pos + delta) - edge) * dir
        } else {
            along
        };
        let raw_next = (raw_now + from_inside).max(0.0);
        let over_next = RUBBER * (1.0 - (-raw_next / RUBBER).exp());
        edge + dir * over_next
    };
    doc.pan_x = resist(doc.pan_x, dx, -b.x, b.x);
    doc.pan_y = resist(doc.pan_y, dy, b.y_lo, b.y_hi);
}

/// The wheel or two fingers in a notebook that shows one spread at a time: first through what does
/// not fit into the view, then to the next page. One push turns one page, however long it rolls on.
fn wheel_turns(ctx: &egui::Context, doc: &mut crate::ui::state::OpenDocument, delta: Vec2) {
    let id = bounds_key(doc).with("wheel_turn");
    let now = ctx.input(|i| i.time);
    let (mut sum, mut last, turned) = ctx
        .data(|d| d.get_temp::<(f32, f64, bool)>(id))
        .unwrap_or_default();
    let mut turned = turned;
    if now - last > 0.12 {
        (sum, turned) = (0.0, false);
    }
    last = now;
    let along = if delta.y.abs() >= delta.x.abs() {
        delta.y
    } else {
        delta.x
    };
    if !turned {
        let bounds = ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc)));
        if let Some(b) = bounds
            && delta.y.abs() >= delta.x.abs()
            && b.y_hi - b.y_lo > 1.0
            && ((delta.y < 0.0 && doc.pan_y > b.y_lo + 0.5)
                || (delta.y > 0.0 && doc.pan_y < b.y_hi - 0.5))
        {
            doc.pan_y = (doc.pan_y + delta.y * 1.18).clamp(b.y_lo, b.y_hi);
            // Reaching the edge and turning the page are two pushes.
            sum = f32::NAN;
        } else {
            sum += along;
            if sum.abs() > 24.0 {
                doc.turn_page(sum < 0.0);
                turned = true;
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, (sum, last, turned)));
}

/// A page that is pulled past its edge turns with the finger.
fn pull_page(ctx: &egui::Context, doc: &mut crate::ui::state::OpenDocument) {
    if doc.notebook.scroll_direction != ScrollDirection::Horizontal
        || crate::ui::motion::reduced(ctx)
    {
        return;
    }
    let Some(b) = ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc))) else {
        return;
    };
    let past = (doc.pan_x.abs() - b.x).clamp(0.0, RUBBER * 0.999);
    // What the finger has moved, before the rubber band.
    let pulled = -RUBBER * (1.0 - past / RUBBER).ln();
    let forward = doc.pan_x < 0.0;
    let held = doc.flip.filter(|f| f.goal.is_none());
    if pulled < 3.0 && held.is_none() {
        return;
    }
    let (layout, count) = (doc.notebook.layout_mode, doc.notebook.pages.len());
    let Some(to) = layout.turned(doc.active_page, count, forward) else {
        doc.flip = None;
        return;
    };
    let mut flip = held
        .filter(|f| f.forward == forward)
        .unwrap_or_else(|| super::flip::Flip::new(doc.active_page, to));
    let wide = doc.notebook.pages[doc.active_page]
        .effective_dimensions_mm()
        .0
        * doc.zoom
        * BASE_PX_PER_MM;
    let dt = ctx.input(|i| i.stable_dt);
    flip.hold((pulled / (2.0 * wide.max(1.0))).min(0.96), dt);
    doc.flip = Some(flip);
}

/// The finger has let go of a page: it goes over or falls back.
fn let_page_go(ctx: &egui::Context, doc: &mut crate::ui::state::OpenDocument) {
    let id = bounds_key(doc);
    let limit = ctx
        .data(|d| d.get_temp::<PanBounds>(id))
        .map_or(0.0, |b| b.x);
    let Some(mut flip) = doc.flip.filter(|f| f.goal.is_none()) else {
        // Without motion a pull is still a turn.
        if doc.notebook.scroll_direction == ScrollDirection::Horizontal
            && crate::ui::motion::reduced(ctx)
            && doc.pan_x.abs() - limit > 42.0
        {
            doc.turn_page(doc.pan_x < 0.0);
        }
        return;
    };
    let over = flip.release();
    let side = doc.pan_x.clamp(-limit, limit);
    if over {
        doc.go_to_page(flip.to);
    }
    doc.pan_x = if over { 0.0 } else { side };
    doc.flip = Some(flip);
    let rest = crate::ui::motion::Spring::new(doc.pan_x);
    ctx.data_mut(|d| d.insert_temp(id.with("sx"), rest));
}

/// The pages to draw while one is being turned: those that lie still, then the two sides of the
/// leaf.
struct Turn {
    leaf: super::flip::Leaf,
    front: Option<usize>,
    back: Option<usize>,
    /// The left end of the back's own place, at the spine.
    back_spine: f32,
    /// A page that turns alone leaves over its own edge.
    alone: Option<Rect>,
}

impl Turn {
    fn new(
        doc: &crate::ui::state::OpenDocument,
        flip: &super::flip::Flip,
        px_per_mm: f32,
        (middle, top): (f32, f32),
        out: &mut Vec<(usize, Rect)>,
    ) -> Self {
        let (pages, layout) = (&doc.notebook.pages, doc.notebook.layout_mode);
        let sides = |page: usize| {
            let pair = layout.spread(page.min(pages.len() - 1), pages.len());
            let mut at = Vec::with_capacity(2);
            Spread::new(pages, layout, pair, px_per_mm).rects(middle, top, &mut at);
            let left = at.iter().copied().find(|p| p.1.center().x < middle - 1.0);
            let right = at.iter().copied().find(|p| p.1.center().x > middle - 1.0);
            (left, right)
        };
        let (early, late) = if flip.forward {
            (sides(flip.from), sides(flip.to))
        } else {
            (sides(flip.to), sides(flip.from))
        };
        let (front, back) = (early.1, late.0);
        out.extend(early.0);
        out.extend(late.1);
        out.extend(front);
        out.extend(back);
        let sheet = front.or(back).map_or(Rect::NOTHING, |p| p.1);
        let single = layout == crate::model::document::PageLayoutMode::Single;
        let spine = if single {
            sheet.left()
        } else {
            middle + SPINE_PX * 0.5
        };
        Self {
            leaf: super::flip::Leaf::new(Pos2::new(spine, top), sheet.size(), flip.leaf()),
            front: front.map(|p| p.0),
            back: back.map(|p| p.0),
            back_spine: middle - SPINE_PX * 0.5,
            alone: single.then_some(sheet),
        }
    }

    /// Take the two sides of the leaf off the canvas and put them back bent. `marks` are where the
    /// pages begin in the list of what is drawn, and its end.
    fn paint(&self, painter: &egui::Painter, marks: &[egui::layers::ShapeIdx], paper: Color32) {
        let ctx = painter.ctx();
        let layer = painter.layer_id();
        let mut sides = [Vec::new(), Vec::new()];
        let mut end = marks.len() - 1;
        for (side, page) in [(1, self.back), (0, self.front)] {
            if page.is_some() && end > 0 {
                sides[side] = super::flip::taken(ctx, layer, marks[end - 1], marks[end]);
                end -= 1;
            }
        }
        let [front, mut back] = sides;
        let mut back_spine = self.back_spine;
        if self.back.is_none() {
            back_spine = self.leaf.spine.x;
            let size = self.leaf.size;
            let at = Pos2::new(back_spine - size.x, self.leaf.spine.y);
            back.push(super::flip::blank(Rect::from_min_size(at, size), paper));
        }
        let painter = match self.alone {
            Some(page) => painter.with_clip_rect(page.intersect(painter.clip_rect())),
            None => painter.clone(),
        };
        painter.extend(self.leaf.shapes(&front, &back, back_spine));
    }
}

/// Spring the pan back inside its limits once the user lets go (critically damped, interruptible).
pub(super) fn settle_pan(ctx: &egui::Context, doc: &mut crate::ui::state::OpenDocument) {
    let Some(b) = ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc))) else {
        return;
    };
    let id = bounds_key(doc);
    let tx = doc.pan_x.clamp(-b.x, b.x);
    let ty = doc.pan_y.clamp(b.y_lo, b.y_hi);
    let mut sx: crate::ui::motion::Spring = ctx
        .data(|d| d.get_temp(id.with("sx")))
        .unwrap_or(crate::ui::motion::Spring::new(doc.pan_x));
    let mut sy: crate::ui::motion::Spring = ctx
        .data(|d| d.get_temp(id.with("sy")))
        .unwrap_or(crate::ui::motion::Spring::new(doc.pan_y));
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
    let mut moving = false;
    if (doc.pan_x - tx).abs() > 0.05 {
        sx.value = doc.pan_x;
        if crate::ui::motion::reduced(ctx) {
            sx = crate::ui::motion::Spring::new(tx);
        } else {
            sx.step(tx, 0.4, 1.0, dt);
        }
        doc.pan_x = sx.value;
        moving = true;
    } else {
        sx = crate::ui::motion::Spring::new(doc.pan_x);
    }
    if (doc.pan_y - ty).abs() > 0.05 {
        sy.value = doc.pan_y;
        if crate::ui::motion::reduced(ctx) {
            sy = crate::ui::motion::Spring::new(ty);
        } else {
            sy.step(ty, 0.4, 1.0, dt);
        }
        doc.pan_y = sy.value;
        moving = true;
    } else {
        sy = crate::ui::motion::Spring::new(doc.pan_y);
    }
    ctx.data_mut(|d| {
        d.insert_temp(id.with("sx"), sx);
        d.insert_temp(id.with("sy"), sy);
    });
    if moving {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
}

/// Precomputed row in `VirtualPageLayout` (offsets relative to document top).
#[derive(Clone, Copy, Debug)]
pub struct VirtualRow {
    pub y_top: f32,
    pub y_bottom: f32,
    pub spread: Spread,
}

/// The pages of one row. In a book the spine is in the middle, also beside a page that lies alone.
#[derive(Clone, Copy, Debug)]
pub struct Spread {
    /// Page, distance from the middle of the view to its left edge, and size.
    pages: [Option<(usize, f32, Vec2)>; 2],
    /// Width and height that both sides need.
    size: Vec2,
}

impl Spread {
    fn new(
        pages: &[crate::model::document::Page],
        layout: crate::model::document::PageLayoutMode,
        (a, b): (usize, Option<usize>),
        px_per_mm: f32,
    ) -> Self {
        let size = |i: usize| {
            let (w, h) = pages[i].effective_dimensions_mm();
            Vec2::new(w, h) * px_per_mm
        };
        let half = SPINE_PX * 0.5;
        let sa = size(a);
        let book = layout != crate::model::document::PageLayoutMode::Single && pages.len() > 1;
        let (pages, wide, high) = match b {
            _ if !book => ([Some((a, -sa.x * 0.5, sa)), None], sa.x, sa.y),
            Some(b) => {
                let sb = size(b);
                (
                    [Some((a, -half - sa.x, sa)), Some((b, half, sb))],
                    sa.x.max(sb.x) * 2.0 + SPINE_PX,
                    sa.y.max(sb.y),
                )
            }
            None => {
                let left = if layout.alone_on_the_right(a) {
                    half
                } else {
                    -half - sa.x
                };
                ([Some((a, left, sa)), None], sa.x * 2.0 + SPINE_PX, sa.y)
            }
        };
        Self {
            pages,
            size: Vec2::new(wide, high),
        }
    }

    fn rects(&self, middle: f32, top: f32, out: &mut Vec<(usize, Rect)>) {
        out.extend(self.pages.iter().flatten().map(|(i, left, size)| {
            let at = Pos2::new(middle + left, top);
            (*i, Rect::from_min_size(at, *size))
        }));
    }
}

/// O(log N) virtualized vertical page layout cache keyed by `(revision, layout_version, page_count, layout_mode, px_per_mm_bits)`.
#[derive(Default, Clone)]
pub struct VirtualPageLayout {
    key: (u64, u64, usize, crate::model::document::PageLayoutMode, u32),
    rows: Vec<VirtualRow>,
    pub total_content_h: f32,
    pub max_row_w: f32,
}

impl VirtualPageLayout {
    pub fn ensure(
        &mut self,
        pages: &[crate::model::document::Page],
        revision: u64,
        layout_version: u64,
        layout_mode: crate::model::document::PageLayoutMode,
        px_per_mm: f32,
    ) {
        let key = (
            revision,
            layout_version,
            pages.len(),
            layout_mode,
            px_per_mm.to_bits(),
        );
        if self.key == key && (!pages.is_empty() || self.rows.is_empty()) {
            return;
        }
        self.key = key;
        self.rows.clear();
        self.max_row_w = 0.0;
        let mut cursor_y = 0.0f32;
        for pair in layout_mode.layout_row_pairs(pages.len()) {
            let spread = Spread::new(pages, layout_mode, pair, px_per_mm);
            self.max_row_w = self.max_row_w.max(spread.size.x);
            self.rows.push(VirtualRow {
                y_top: cursor_y,
                y_bottom: cursor_y + spread.size.y,
                spread,
            });
            cursor_y += spread.size.y + PAGE_GAP_PX;
        }
        self.total_content_h = (cursor_y - PAGE_GAP_PX).max(0.0);
    }

    /// The first page of the row at the top of the view, and how far that row is scrolled past.
    pub fn row_at_top(&self, pan_y: f32) -> (usize, f32) {
        // A row of which only the gap or a hair is left does not count.
        let at = self.rows.partition_point(|r| r.y_bottom < -pan_y + 24.0);
        let row = self.rows.get(at).or(self.rows.last());
        row.map_or((0, 0.0), |r| {
            let first = r.spread.pages[0].map_or(0, |p| p.0);
            (first, -pan_y - r.y_top)
        })
    }

    pub fn visible_page_rects(
        &self,
        viewport_rect: Rect,
        top_margin: f32,
        pan_x: f32,
        pan_y: f32,
        overscan_px: f32,
        out: &mut Vec<(usize, Rect)>,
    ) {
        out.clear();
        let Some(last) = self.rows.last() else {
            return;
        };
        let origin_y = viewport_rect.top() + top_margin + pan_y;
        let middle = viewport_rect.center().x + pan_x;
        let vis_y_min = viewport_rect.top() - overscan_px - origin_y;
        let vis_y_max = viewport_rect.bottom() + overscan_px - origin_y;
        let start = self.rows.partition_point(|r| r.y_bottom < vis_y_min);
        for r in self.rows[start..]
            .iter()
            .take_while(|r| r.y_top <= vis_y_max)
        {
            r.spread.rects(middle, origin_y + r.y_top, out);
        }
        if out.is_empty() {
            let r = self.rows.get(start).unwrap_or(last);
            r.spread.rects(middle, origin_y + r.y_top, out);
        }
    }
}

/// Get the pictures, the PDF and the ink of a page ready before it comes into view.
fn prepare_page(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_idx: usize,
    size: Vec2,
    px_per_mm: f32,
) {
    let side = size.x.max(size.y) * ctx.pixels_per_point();
    let doc = &mut app.open_docs[tab_idx];
    thread_local! {
        static MISSING_IMG_SCRATCH: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    MISSING_IMG_SCRATCH.with(|cell| {
        let mut names = cell.borrow_mut();
        names.clear();
        for im in &doc.notebook.pages[page_idx].images {
            if !doc.textures.contains_key(&im.asset_name) {
                names.push(im.asset_name.clone());
            }
        }
        for n in names.iter() {
            doc.prefetch_image_texture(ctx, n);
        }
    });
    let doc_id = doc.notebook.id;
    let _ = doc.pdf_view.texture_with_color_priority(
        ctx,
        doc_id,
        &doc.notebook.pages[page_idx],
        &doc.assets,
        side,
        app.tools.page_color_mode,
        1,
    );
    let rev = doc.notebook.revision;
    let page = &doc.notebook.pages[page_idx];
    app.ink_cache.prefetch(
        ctx,
        page,
        px_per_mm,
        page.theme == crate::model::document::PaperTheme::Dark,
        rev,
    );
}

/// How far the pages are moved to the side. One that is being turned stays where it is bound.
fn resting_pan(ctx: &egui::Context, doc: &crate::ui::state::OpenDocument) -> f32 {
    if doc.flip.is_none() {
        return doc.pan_x;
    }
    let limit = ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc)));
    let limit = limit.map_or(0.0, |b| b.x);
    doc.pan_x.clamp(-limit, limit)
}

/// The zoom at which a spread is seen whole.
fn fitting_zoom(spread_at_1: Vec2, room: Vec2) -> f32 {
    let w = (room.x - SPINE_PX) / (spread_at_1.x - SPINE_PX).max(1.0);
    let h = room.y / spread_at_1.y.max(1.0);
    w.min(h).clamp(0.25, 8.0)
}

/// Fit the whole spread into the view as long as the reader has not zoomed. A notebook that
/// scrolls is only made narrower when it does not fit any more.
fn fit_pages(doc: &mut crate::ui::state::OpenDocument, view: Rect, top_margin: f32) {
    let Some(last) = doc.fit else { return };
    let count = doc.notebook.pages.len();
    if count == 0 || doc.notebook.kind == DocumentKind::Whiteboard {
        return;
    }
    if last > 0.0 && (doc.zoom - last).abs() > 1e-4 {
        doc.fit = None;
        return;
    }
    let layout = doc.notebook.layout_mode;
    let spread = |page| {
        let pair = layout.spread(page, count);
        Spread::new(&doc.notebook.pages, layout, pair, BASE_PX_PER_MM).size
    };
    let page = doc.active_page.min(count - 1);
    let room = Vec2::new(view.width() - 48.0, view.height() - top_margin - 24.0);
    if doc.notebook.scroll_direction == ScrollDirection::Horizontal {
        let zoom = fitting_zoom(spread(page), room);
        if (zoom - last).abs() > 1e-4 {
            doc.zoom = zoom;
            (doc.pan_x, doc.pan_y) = (0.0, 0.0);
        }
        doc.fit = Some(zoom);
    } else {
        doc.fit = None;
        if layout != crate::model::document::PageLayoutMode::Single {
            // A notebook that was only just opened stays where it was read.
            let zoom = fitting_zoom(Vec2::new(spread(page).x, 1.0), room);
            if zoom < doc.zoom {
                doc.pan_x = 0.0;
                doc.pan_y *= zoom / doc.zoom;
                doc.zoom = zoom;
            }
        }
    }
}

pub(super) fn render_document_viewport(
    ui: &mut Ui,
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    viewport_rect: Rect,
    interactive_primary: bool,
) {
    let Some(doc_kind) = app.open_docs.get(tab_idx).map(|d| d.notebook.kind) else {
        return;
    };
    if doc_kind == DocumentKind::TextDocument {
        show_text_document_editor(ui, app, tab_idx);
        return;
    }

    // Allocate interactive canvas response
    let response = ui.allocate_rect(viewport_rect, Sense::click_and_drag());
    crate::ui::spoken::name(response.id, || {
        let doc = &app.open_docs[tab_idx];
        let (at, pages) = (doc.active_page, &doc.notebook.pages);
        let text = pages.get(at).map(|p| p.searchable_text());
        let text: String = text.unwrap_or_default().chars().take(4000).collect();
        crate::i18n::fill(
            "Page {} of {}. {}",
            &[&(at + 1), &pages.len(), &text.trim()],
        )
    });
    // Pages can be seen further than they can be written on: under the bars.
    let seen = if ui.clip_rect().contains_rect(viewport_rect) {
        ui.clip_rect()
    } else {
        viewport_rect
    };
    let painter = ui.painter().with_clip_rect(seen.intersect(ui.clip_rect()));

    let top_margin = if app.split_ui.presentation_mode {
        18.0
    } else {
        62.0
    };

    if interactive_primary {
        let rb_id = egui::Id::unique(("palm_first_vp_snap", tab_idx));
        if app.frame_input.finger_gesture_started
            && let Some(doc) = app.open_docs.get(tab_idx)
        {
            ctx.data_mut(|d| d.insert_temp(rb_id, (doc.pan_x, doc.pan_y, doc.zoom)));
        }
        if app.frame_input.palm_rollback_viewport
            && let Some((sx, sy, sz)) = ctx.data_mut(|d| d.remove_temp::<(f32, f32, f32)>(rb_id))
            && let Some(doc) = app.open_docs.get_mut(tab_idx)
        {
            doc.pan_x = sx;
            doc.pan_y = sy;
            doc.zoom = sz;
            let bid = bounds_key(doc);
            ctx.data_mut(|d| {
                d.remove::<crate::ui::motion::Spring>(bid.with("sx"));
                d.remove::<crate::ui::motion::Spring>(bid.with("sy"));
            });
        }
    }

    // Two-finger pinch + pan (touch). Anchored at the pinch centre; never draws.
    let pinch = if interactive_primary {
        app.frame_input.pinch
    } else {
        None
    };
    let mt = pinch;
    let mut zoomed_this_frame = false;
    if let Some(pc) = pinch
        && viewport_rect.contains(pc.center)
    {
        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
            if app.tools.allow_pinch_zoom && (pc.zoom - 1.0).abs() > 1e-4 {
                zoom_about_ex(doc, pc.zoom, pc.center, viewport_rect, top_margin, true);
                zoomed_this_frame = true;
            }
            doc.pan_x += pc.translation.x;
            doc.pan_y += pc.translation.y;
            let bid = bounds_key(doc);
            ctx.data_mut(|d| {
                d.remove::<crate::ui::motion::Spring>(bid.with("sx"));
                d.remove::<crate::ui::motion::Spring>(bid.with("sy"));
            });
        }
    } else {
        // Accept mouse-wheel / trackpad scroll anywhere over the canvas (including Page 0 before focus/hover sticks).
        // NOTE: `ctx.layer_id_at` takes the egui context lock, so it must never run inside an
        // `ctx.input(..)` closure (egui's lock is not re-entrant: doing so froze NoteTypeSys on open).
        let pointer_over_canvas = response.hovered() || {
            let hover = ctx.input(|i| i.pointer.hover_pos());
            hover.is_some_and(|p| {
                viewport_rect.contains(p)
                    && ctx
                        .layer_id_at(p)
                        .is_none_or(|l| l.order == egui::Order::Background)
            })
        };
        let (scroll_delta, ctrl_down, zoom_delta, dt) = ctx.input(|i| {
            (
                i.smooth_scroll_delta,
                i.modifiers.ctrl || i.modifiers.command,
                i.zoom_delta(),
                i.stable_dt.clamp(0.001, 0.05),
            )
        });
        let anchor = response
            .hover_pos()
            .or_else(|| ctx.input(|i| i.pointer.hover_pos()))
            .unwrap_or(viewport_rect.center());
        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
            let wheel_key = egui::Id::unique(("canvas_wheel_target", doc.notebook.id));
            if pointer_over_canvas && zoom_delta != 1.0 {
                let bid = bounds_key(doc);
                ctx.data_mut(|d| {
                    d.remove::<Vec2>(wheel_key);
                    d.remove::<crate::ui::motion::Spring>(bid.with("sx"));
                    d.remove::<crate::ui::motion::Spring>(bid.with("sy"));
                });
                zoom_about(doc, zoom_delta, anchor, viewport_rect, top_margin);
                zoomed_this_frame = true;
            } else if pointer_over_canvas && ctrl_down && scroll_delta.y.abs() > 0.1 {
                let bid = bounds_key(doc);
                ctx.data_mut(|d| {
                    d.remove::<Vec2>(wheel_key);
                    d.remove::<crate::ui::motion::Spring>(bid.with("sx"));
                    d.remove::<crate::ui::motion::Spring>(bid.with("sy"));
                });
                let factor = (1.0 + scroll_delta.y * 0.0025).clamp(0.8, 1.25);
                zoom_about(doc, factor, anchor, viewport_rect, top_margin);
                zoomed_this_frame = true;
            } else if pointer_over_canvas && scroll_delta != Vec2::ZERO {
                if doc.notebook.scroll_direction == ScrollDirection::Horizontal
                    && doc.notebook.kind != DocumentKind::Whiteboard
                {
                    wheel_turns(ctx, doc, scroll_delta);
                } else if crate::ui::motion::reduced(ctx) {
                    apply_pan(ctx, doc, scroll_delta.x, scroll_delta.y);
                } else {
                    let mut target = ctx
                        .data(|d| d.get_temp::<Vec2>(wheel_key))
                        .unwrap_or(Vec2::new(doc.pan_x, doc.pan_y));
                    if (target.x - doc.pan_x).abs() > 520.0 || (target.y - doc.pan_y).abs() > 520.0
                    {
                        target = Vec2::new(doc.pan_x, doc.pan_y);
                    }
                    target += scroll_delta * 1.18;
                    if let Some(b) = ctx.data(|d| d.get_temp::<PanBounds>(bounds_key(doc))) {
                        target.x = target.x.clamp(-b.x, b.x);
                        target.y = target.y.clamp(b.y_lo, b.y_hi);
                    }
                    ctx.data_mut(|d| d.insert_temp(wheel_key, target));
                    let alpha = 1.0 - (-20.0 * dt).exp();
                    apply_pan(
                        ctx,
                        doc,
                        (target.x - doc.pan_x) * alpha,
                        (target.y - doc.pan_y) * alpha,
                    );
                    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                }
            } else if let Some(target) = ctx.data(|d| d.get_temp::<Vec2>(wheel_key)) {
                let dx = target.x - doc.pan_x;
                let dy = target.y - doc.pan_y;
                if crate::ui::motion::reduced(ctx) {
                    apply_pan(ctx, doc, dx, dy);
                    ctx.data_mut(|d| d.remove::<Vec2>(wheel_key));
                } else if dx.abs() > 0.35 || dy.abs() > 0.35 {
                    let alpha = 1.0 - (-20.0 * dt).exp();
                    apply_pan(ctx, doc, dx * alpha, dy * alpha);
                    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                } else {
                    ctx.data_mut(|d| d.remove::<Vec2>(wheel_key));
                }
            }
        }
    }

    // Pinch released past a limit: spring back (no hard stop, no jump)
    if interactive_primary
        && mt.is_none()
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
    {
        settle_zoom(ctx, doc, viewport_rect, top_margin);
    }

    // Released outside the scroll limits: spring back (never fight an active zoom with stale bounds)
    let pan_input_active = zoomed_this_frame
        || app.frame_input.pan != Vec2::ZERO
        || mt.is_some()
        || (response.hovered() && ctx.input(|i| i.smooth_scroll_delta != Vec2::ZERO))
        || response.dragged();
    if interactive_primary
        && !pan_input_active
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
    {
        let_page_go(ctx, doc);
        settle_pan(ctx, doc);
    }

    // One-finger pan (+ momentum) from the input tracker
    let space_held = ctx.input(|i| i.key_down(egui::Key::Space));
    if interactive_primary && app.frame_input.pan != Vec2::ZERO && mt.is_none() {
        let d = app.frame_input.pan;
        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
            apply_pan(ctx, doc, d.x, d.y);
            pull_page(ctx, doc);
        }
    }

    // Middle-mouse / right-mouse drag pan
    let mid_or_sec_drag = response.dragged_by(egui::PointerButton::Middle)
        || response.dragged_by(egui::PointerButton::Secondary);
    if mid_or_sec_drag && let Some(doc) = app.open_docs.get_mut(tab_idx) {
        let d = response.drag_delta();
        apply_pan(ctx, doc, d.x, d.y);
        pull_page(ctx, doc);
    }
    let alt_held = ctx.input(|i| i.modifiers.alt);

    // Virtualized page rects in screen space (O(log N) binary search over cached rows, zero per-frame O(N) scan)
    thread_local! {
        static PAGE_RECTS_SCRATCH: std::cell::RefCell<Vec<(usize, Rect)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let (
        zoom,
        pan_x,
        pan_y,
        scroll_dir,
        active_page,
        layout_content_h,
        layout_max_w,
        px_per_mm,
        mut page_rects,
    ) = {
        let doc = &mut app.open_docs[tab_idx];
        fit_pages(doc, viewport_rect, top_margin);
        let zoom = doc.zoom;
        let pan_x = doc.pan_x;
        let pan_y = doc.pan_y;
        let scroll_dir = doc.notebook.scroll_direction;
        let layout_mode = doc.notebook.layout_mode;
        let active_page = doc.active_page;
        let px_per_mm = BASE_PX_PER_MM
            * if zoom.is_finite() {
                zoom.clamp(0.1, 10.0)
            } else {
                1.0
            };
        let mut rects = PAGE_RECTS_SCRATCH.with(|c| std::mem::take(&mut *c.borrow_mut()));
        rects.clear();
        let (content_h, max_w) = match scroll_dir {
            ScrollDirection::Vertical => {
                doc.virtual_layout.ensure(
                    &doc.notebook.pages,
                    doc.notebook.revision,
                    doc.layout_version,
                    layout_mode,
                    px_per_mm,
                );
                doc.virtual_layout.visible_page_rects(
                    viewport_rect,
                    top_margin,
                    pan_x,
                    pan_y,
                    viewport_rect.height() * 2.0,
                    &mut rects,
                );
                (
                    doc.virtual_layout.total_content_h,
                    doc.virtual_layout.max_row_w,
                )
            }
            ScrollDirection::Horizontal => {
                if !doc.notebook.pages.is_empty() {
                    let pages = &doc.notebook.pages;
                    let pair = layout_mode.spread(active_page.min(pages.len() - 1), pages.len());
                    let spread = Spread::new(pages, layout_mode, pair, px_per_mm);
                    let middle = viewport_rect.center().x + resting_pan(ctx, doc);
                    let top = viewport_rect.top() + top_margin + pan_y;
                    spread.rects(middle, top, &mut rects);
                    (spread.size.y, spread.size.x)
                } else {
                    (0.0, 0.0)
                }
            }
        };
        (
            zoom,
            pan_x,
            pan_y,
            scroll_dir,
            active_page,
            content_h,
            max_w,
            px_per_mm,
            rects,
        )
    };
    let _ = (zoom, pan_x, pan_y, active_page);

    // Publish this frame's scroll limits (used next frame by apply_pan / settle_pan)
    {
        let doc = &app.open_docs[tab_idx];
        let key = bounds_key(doc);
        if doc.notebook.kind != DocumentKind::Whiteboard {
            let content_h = layout_content_h;
            let max_w = layout_max_w;
            // A spread that is seen whole has nowhere to go.
            let still = scroll_dir == ScrollDirection::Horizontal;
            let (hi, foot, side) = if still {
                (0.0, 24.0, 0.0)
            } else {
                (24.0, 70.0, 60.0)
            };
            let lo = -(content_h - (viewport_rect.height() - top_margin - foot)).max(0.0);
            let lo = if still && lo > -1.0 { 0.0 } else { lo };
            let bx = ((max_w - viewport_rect.width()) * 0.5).max(0.0) + side;
            ctx.data_mut(|d| {
                d.insert_temp(
                    key,
                    PanBounds {
                        x: bx,
                        y_lo: lo.min(hi),
                        y_hi: hi,
                    },
                )
            });
        } else {
            ctx.data_mut(|d| d.remove::<PanBounds>(key));
        }
    }

    // Of two pages side by side, the one that was last touched is the one that is worked on.
    if interactive_primary
        && response.is_pointer_button_down_on()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(&(page, _)) = page_rects.iter().find(|(_, r)| r.contains(pos))
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
    {
        doc.active_page = page;
    }

    // Track which page is closest to viewport center in vertical scroll mode
    if scroll_dir == ScrollDirection::Vertical && !page_rects.is_empty() {
        let vc_y = viewport_rect.center().y;
        let active = app.open_docs[tab_idx].active_page;
        let far = |(i, r): &(usize, Rect)| ((r.center().y - vc_y).abs(), *i != active);
        if let Some((best_idx, _)) = page_rects.iter().min_by(|a, b| {
            let (a, b) = (far(a), far(b));
            a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
        }) && let Some(doc) = app.open_docs.get_mut(tab_idx)
        {
            doc.active_page = *best_idx;
        }
    }

    app.last_page_rects.clone_from(&page_rects);
    app.last_px_per_mm = px_per_mm;

    // Handle active drawing / erasing / lasso / text / sticky / element stamping BEFORE painting
    // pages so every incoming pen/mouse sample renders on the exact same frame (zero +1 frame lag).
    if interactive_primary && !mid_or_sec_drag {
        let _t = crate::perf::scope(crate::perf::Metric::ToolInput);
        if app.open_docs[tab_idx].unhydrated_pages.is_empty() {
            handle_canvas_tool_input(
                ctx,
                app,
                tab_idx,
                &page_rects,
                px_per_mm,
                &response,
                viewport_rect,
                space_held,
            );
        } else {
            let doc = &app.open_docs[tab_idx];
            let ready: Vec<_> = page_rects
                .iter()
                .copied()
                .filter(|(index, _)| doc.page_is_ready(*index))
                .collect();
            if doc.page_is_ready(doc.active_page) || !ready.is_empty() {
                handle_canvas_tool_input(
                    ctx,
                    app,
                    tab_idx,
                    &ready,
                    px_per_mm,
                    &response,
                    viewport_rect,
                    space_held,
                );
            }
        }
    }

    // Render all visible pages using Quadtree spatial culling
    let mut clicked_pdf_link_target: Option<usize> = None;
    let mut clicked_hyperlink: Option<crate::model::ink::HyperlinkTarget> = None;
    type DoubleClickedImage = (usize, Uuid, Option<String>, Option<[f32; 4]>);
    let mut double_clicked_image: Option<DoubleClickedImage> = None;
    let mut clicked_image_select: Option<(usize, Uuid, Aabb)> = None;
    let mut clicked_audio_stroke: Option<(Uuid, u64)> = None;
    let mut clicked_tape_toggle: Option<(usize, Uuid)> = None;
    let mut clicked_smart_field: Option<(usize, Uuid)> = None;
    let pointer_pos = response.hover_pos().or_else(|| ctx.pointer_latest_pos());
    thread_local! {
        static VIS_SCRATCH: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let mut vis_stroke_scratch = VIS_SCRATCH.with(|c| std::mem::take(&mut *c.borrow_mut()));
    let mut ahead: [Option<usize>; 3] = [None; 3];
    if !page_rects.is_empty() {
        let mut min_p = usize::MAX;
        let mut max_p = 0usize;
        for &(idx, r) in &page_rects {
            if r.intersects(seen.expand(40.0)) {
                min_p = min_p.min(idx);
                max_p = max_p.max(idx);
            }
        }
        if min_p <= max_p {
            // How far the notebook has been read, in pages.
            let at = page_rects
                .iter()
                .find(|(i, _)| *i == min_p)
                .map_or(0.0, |&(i, r)| {
                    let gone = if scroll_dir == ScrollDirection::Vertical {
                        (seen.top() - r.top()) / r.height().max(1.0)
                    } else {
                        (seen.left() - r.left()) / r.width().max(1.0)
                    };
                    i as f32 + gone.clamp(0.0, 1.0)
                });
            let id = egui::Id::unique(("read_to", app.open_docs[tab_idx].notebook.id));
            let (was, down) = ctx
                .data(|d| d.get_temp::<(f32, bool)>(id))
                .unwrap_or((at, true));
            let down = if (at - was).abs() < 0.001 {
                down
            } else {
                at > was
            };
            ctx.data_mut(|d| d.insert_temp(id, (at, down)));
            ahead = pages_ahead(min_p, max_p, down);
            let doc_id = app.open_docs[tab_idx].notebook.id;
            crate::engine::asyncload::Loader::global().set_doc_window(
                doc_id,
                min_p,
                max_p,
                interactive_primary,
            );
        }
    }

    // A page that is being turned: more pages are drawn than are there to work on.
    let mut turning_rects = Vec::new();
    let turn = {
        let doc = &mut app.open_docs[tab_idx];
        if crate::ui::motion::reduced(ctx)
            || (interactive_primary
                && response.is_pointer_button_down_on()
                && !mid_or_sec_drag
                && doc.flip.is_some_and(|f| f.goal.is_some()))
        {
            doc.flip = None;
        }
        if let Some(flip) = &mut doc.flip {
            let dt = ctx.input(|i| i.stable_dt);
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            if !flip.step(dt) {
                doc.flip = None;
            }
        }
        doc.flip.map(|flip| {
            let at = (
                viewport_rect.center().x + resting_pan(ctx, doc),
                viewport_rect.top() + top_margin + doc.pan_y,
            );
            Turn::new(doc, &flip, px_per_mm, at, &mut turning_rects)
        })
    };
    let mut marks = Vec::new();
    let mut paper = Color32::WHITE;
    let next_shape = || ctx.graphics_mut(|g| g.entry(painter.layer_id()).next_idx());
    let drawn = if turn.is_some() {
        &turning_rects
    } else {
        &page_rects
    };
    for &(page_idx, page_rect) in drawn {
        if turn.is_some() {
            marks.push(next_shape());
        }
        let interactive_primary = interactive_primary && turn.is_none();
        let board = doc_kind == DocumentKind::Whiteboard;
        if !board && !page_rect.intersects(seen.expand(40.0)) {
            // Prefetch immediately adjacent pages (visible_pages ± 2) so scrolling stays tear-free without decoding far ahead.
            if ahead.contains(&Some(page_idx))
                && page_rect.intersects(viewport_rect.expand(viewport_rect.height() * 2.0))
            {
                prepare_page(ctx, app, tab_idx, page_idx, page_rect.size(), px_per_mm);
            }
            continue;
        }

        if !app.open_docs[tab_idx].page_is_ready(page_idx) {
            let visible = page_rect.intersect(viewport_rect);
            if visible.is_positive() {
                painter.rect_filled(page_rect, 8.0, card_fill());
                painter.text(
                    visible.center(),
                    egui::Align2::CENTER_CENTER,
                    crate::i18n::say("Loading page…"),
                    crate::ui::nsm::role_font(notesys_design_system::nsm::TypeRole::Body),
                    crate::ui::theme::text_muted(),
                );
            }
            continue;
        }

        // Single-pass pre-resolve using a reusable TLS buffer (zero Vec allocation per frame).
        {
            thread_local! {
                static VISIBLE_IMG_SCRATCH: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
            }
            let doc = &mut app.open_docs[tab_idx];
            let now = ctx.cumulative_pass_nr();
            VISIBLE_IMG_SCRATCH.with(|cell| {
                let mut names = cell.borrow_mut();
                names.clear();
                for im in &doc.notebook.pages[page_idx].images {
                    // Cached and on screen: mark it drawn so the cache never evicts it.
                    match doc.texture_used.get_mut(&im.asset_name) {
                        Some(used) if doc.textures.contains_key(&im.asset_name) => {
                            *used = (*used).max(now)
                        }
                        _ => names.push(im.asset_name.clone()),
                    }
                }
                for asset in names.iter() {
                    let _ = doc.resolve_image_texture(ctx, asset);
                }
            });
        }

        let doc = &mut app.open_docs[tab_idx];
        let paper_texture =
            if let Some(key) = doc.notebook.pages[page_idx].background_asset.as_deref() {
                match (doc.textures.get(key), doc.texture_used.get_mut(key)) {
                    (Some(tex), Some(used)) => {
                        *used = (*used).max(ctx.cumulative_pass_nr());
                        Some(tex.clone())
                    }
                    _ => {
                        let owned = key.to_owned();
                        doc.resolve_image_texture(ctx, &owned)
                    }
                }
            } else {
                None
            };
        let doc_id = doc.notebook.id;
        let pdf_texture = doc.pdf_view.texture_with_color(
            ctx,
            doc_id,
            &doc.notebook.pages[page_idx],
            &doc.assets,
            page_rect.width().max(page_rect.height()) * ctx.pixels_per_point(),
            app.tools.page_color_mode,
        );

        // Compute visible page-space AABB for culling
        let vis = if board {
            seen
        } else {
            page_rect.intersect(seen)
        };
        let close_up = doc.pdf_view.close_up(
            ctx,
            doc_id,
            &doc.notebook.pages[page_idx],
            &doc.assets,
            page_rect,
            vis,
            app.tools.page_color_mode,
        );
        let cull_aabb = Aabb {
            min_x: (vis.left() - page_rect.left()) / px_per_mm - 8.0,
            min_y: (vis.top() - page_rect.top()) / px_per_mm - 8.0,
            max_x: (vis.right() - page_rect.left()) / px_per_mm + 8.0,
            max_y: (vis.bottom() - page_rect.top()) / px_per_mm + 8.0,
        };

        let doc = &app.open_docs[tab_idx];
        let page = &doc.notebook.pages[page_idx];
        crate::engine::smoothing::set_dark_ink(
            page.theme == crate::model::document::PaperTheme::Dark,
        );
        // Strokes to draw as vectors: found lazily, because a cached page does not need a quadtree.
        vis_stroke_scratch.clear();

        let base_bg = page
            .margin_fill
            .unwrap_or_else(|| page.theme.bg_color())
            .to_egui();
        let proc_bg =
            app.tools
                .page_color_mode
                .process_rgb([base_bg.r(), base_bg.g(), base_bg.b()]);
        let paper_fill = Color32::from_rgb(proc_bg[0], proc_bg[1], proc_bg[2]);
        if !board {
            let shadow = egui::Shadow {
                offset: [0, 4],
                blur: 20,
                spread: 0,
                color: crate::ui::surfaces::SHADOW,
            };
            painter.add(shadow.as_shape(page_rect, 2));
            painter.rect_filled(page_rect, CornerRadius::same(2), paper_fill);
        }

        paper = paper_fill;
        let page_painter = painter.with_clip_rect(vis);

        // 1. Paper Template Lines
        if board {
            painter.rect_filled(seen, 0., paper_fill);
            paint_board_template(&page_painter, page, page_rect.min, seen, px_per_mm);
        } else {
            paint_page_template(&page_painter, page, page_rect, px_per_mm);
        }
        super::measurement_tools::paint_grid_overlay(
            &page_painter,
            page,
            page_rect,
            px_per_mm,
            &app.snap,
        );

        // 2. Imported PDF Text Layer & Interactive Hyperlinks
        if let Some(tex) = &pdf_texture {
            crate::engine::pdf_view::paint_turned(
                &page_painter,
                tex.id(),
                page_rect,
                page.rotation_deg,
                Color32::WHITE,
            );
        }
        if let Some((tex, at)) = &close_up {
            crate::engine::pdf_view::paint_turned(
                &page_painter,
                tex.id(),
                *at,
                page.rotation_deg,
                Color32::WHITE,
            );
        }
        if let Some(tex) = &paper_texture {
            crate::engine::pdf_view::paint_turned(
                &page_painter,
                tex.id(),
                page_rect,
                page.rotation_deg,
                Color32::WHITE,
            );
        }
        paint_pdf_layer(
            &page_painter,
            page,
            page_rect,
            px_per_mm,
            pdf_texture.is_none(),
            (pointer_pos, response.clicked()),
            &mut clicked_pdf_link_target,
        );
        super::document_tools::paint_watermarks(&page_painter, page, page_rect, px_per_mm, false);

        // 3. Embedded Images (with full rotation & UV crop support + click-to-select)
        for img in &page.images {
            if !crate::model::layers::is_layer_visible(
                &doc.notebook.layers,
                doc.notebook.focus_layer_id,
                img.layer_id,
            ) {
                continue;
            }
            let geo = crate::model::boxes::BoxGeo::from_xywh(
                img.x,
                img.y,
                img.width.max(8.0),
                img.height.max(8.0),
                img.rotation_deg,
            );
            let r = Rect::from_min_size(
                Pos2::new(
                    page_rect.left() + img.x * px_per_mm,
                    page_rect.top() + img.y * px_per_mm,
                ),
                Vec2::new(img.width * px_per_mm, img.height * px_per_mm),
            );
            let corners_scr = geo.corners().map(|p| {
                Pos2::new(
                    page_rect.left() + p.0 * px_per_mm,
                    page_rect.top() + p.1 * px_per_mm,
                )
            });
            if let Some(tex) = doc.textures.get(&img.asset_name) {
                let uv = img
                    .crop_uv
                    .map(|u| Rect::from_min_max(Pos2::new(u[0], u[1]), Pos2::new(u[2], u[3])))
                    .unwrap_or_else(|| Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
                if img.crop_polygon.len() >= 3 {
                    // GPU fan-triangulated freehand polygon image crop (`PageImage::crop_polygon`).
                    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
                    let (mut cu, mut cv) = (0.0_f32, 0.0_f32);
                    for &(u, v) in &img.crop_polygon {
                        cu += u.clamp(0.0, 1.0);
                        cv += v.clamp(0.0, 1.0);
                    }
                    let inv_n = 1.0 / img.crop_polygon.len() as f32;
                    cu *= inv_n;
                    cv *= inv_n;
                    let map_pt = |u: f32, v: f32| -> (Pos2, Pos2) {
                        let u = u.clamp(0.0, 1.0);
                        let v = v.clamp(0.0, 1.0);
                        let [tl, tr, _, bl] = corners_scr;
                        let pos = tl + (tr - tl) * u + (bl - tl) * v;
                        let tex_uv =
                            Pos2::new(uv.left() + u * uv.width(), uv.top() + v * uv.height());
                        (pos, tex_uv)
                    };
                    let (cpos, cuv) = map_pt(cu, cv);
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: cpos,
                        uv: cuv,
                        color: Color32::WHITE,
                    });
                    for &(u, v) in &img.crop_polygon {
                        let (pos, tex_uv) = map_pt(u, v);
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos,
                            uv: tex_uv,
                            color: Color32::WHITE,
                        });
                    }
                    let m = img.crop_polygon.len() as u32;
                    for i in 0..m {
                        mesh.indices.push(0);
                        mesh.indices.push(1 + i);
                        mesh.indices.push(1 + ((i + 1) % m));
                    }
                    page_painter.add(EguiShape::mesh(mesh));
                } else if img.rotation_deg.abs() < 1e-3 {
                    page_painter.image(tex.id(), r, uv, Color32::WHITE);
                } else {
                    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
                    let uvs = [
                        uv.left_top(),
                        uv.right_top(),
                        uv.right_bottom(),
                        uv.left_bottom(),
                    ];
                    for (pos_c, uv_c) in corners_scr.into_iter().zip(uvs) {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: pos_c,
                            uv: uv_c,
                            color: Color32::WHITE,
                        });
                    }
                    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                    page_painter.add(EguiShape::mesh(mesh));
                }
            } else {
                let mut outline = corners_scr.to_vec();
                outline.push(corners_scr[0]);
                page_painter.add(EguiShape::line(
                    outline,
                    EguiStroke::new(1.0_f32, border_subtle()),
                ));
            }
            let hit_img = pointer_pos.is_some_and(|pos| {
                let mm = (
                    (pos.x - page_rect.left()) / px_per_mm,
                    (pos.y - page_rect.top()) / px_per_mm,
                );
                geo.contains(mm)
            });
            if interactive_primary && hit_img {
                if response.double_clicked() {
                    double_clicked_image =
                        Some((page_idx, img.id, img.latex_source.clone(), img.crop_uv));
                } else if response.clicked_by(egui::PointerButton::Primary)
                    && matches!(
                        app.tools.active_tool,
                        ActiveTool::Lasso
                            | ActiveTool::PanHand
                            | ActiveTool::Image
                            | ActiveTool::TextBox
                    )
                    && doc.active_text_box_id.is_none()
                    && !textbox::consume_tb_dismissed(ctx)
                {
                    let (mn, mx) = geo.aabb();
                    clicked_image_select = Some((
                        page_idx,
                        img.id,
                        Aabb {
                            min_x: mn.0,
                            min_y: mn.1,
                            max_x: mx.0,
                            max_y: mx.1,
                        },
                    ));
                }
            }
            let single_img_sel = doc.lasso.page_index == page_idx
                && doc.lasso.image_ids == [img.id]
                && doc.lasso.stroke_ids.is_empty()
                && doc.lasso.shape_ids.is_empty()
                && doc.lasso.text_ids.is_empty()
                && doc.lasso.sticky_ids.is_empty();
            if doc.lasso.page_index == page_idx
                && doc.lasso.image_ids.contains(&img.id)
                && !single_img_sel
            {
                let mut outline = corners_scr.to_vec();
                outline.push(corners_scr[0]);
                page_painter.add(EguiShape::line(
                    outline,
                    EguiStroke::new(2.0_f32, accent_color()),
                ));
            }
        }

        if app.tools.show_annotations {
            // Text box backgrounds sit beneath ink so handwriting stays crisp over them.
            for tb in &page.text_boxes {
                if !crate::model::layers::is_layer_visible(
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    tb.layer_id,
                ) {
                    continue;
                }
                if doc.active_text_box_id == Some(tb.id) {
                    continue;
                }
                if let Some(bg) = tb.background {
                    let fill = crate::engine::smoothing::ink_color(bg).to_egui();
                    let r = Rect::from_min_size(
                        Pos2::new(
                            page_rect.left() + tb.x * px_per_mm,
                            page_rect.top() + tb.y * px_per_mm,
                        ),
                        Vec2::new(tb.width * px_per_mm, tb.height * px_per_mm),
                    );
                    if tb.rotation_deg.abs() < 1e-3 {
                        page_painter.rect_filled(r, CornerRadius::same(4), fill);
                    } else {
                        let corners: Vec<Pos2> =
                            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                                .iter()
                                .map(|(sx, sy)| {
                                    let d = crate::model::boxes::rot(
                                        (sx * r.width() * 0.5, sy * r.height() * 0.5),
                                        tb.rotation_deg,
                                    );
                                    Pos2::new(r.center().x + d.0, r.center().y + d.1)
                                })
                                .collect();
                        page_painter.add(EguiShape::convex_polygon(
                            corners,
                            fill,
                            egui::Stroke::NONE,
                        ));
                    }
                }
            }

            let has_lasso_strokes =
                doc.lasso.page_index == page_idx && !doc.lasso.stroke_ids.is_empty();

            // Dense pages: draw the ink as cached tiles, plus any strokes added since as vectors.
            let layers_filtering = !doc.notebook.layers.is_empty()
                && (doc.notebook.focus_layer_id.is_some()
                    || doc.notebook.layers.iter().any(|l| !l.visible));
            let ink_blocked = board
                || layers_filtering
                || app.audio.is_playing()
                || (doc.lasso.page_index == page_idx && !doc.lasso.stroke_ids.is_empty());
            let draw_res = app.ink_cache.draw(
                ctx,
                &page_painter,
                page,
                page_rect,
                vis,
                px_per_mm,
                page.theme == crate::model::document::PaperTheme::Dark,
                doc.notebook.revision,
                ink_blocked,
            );
            let chunked_drew_all =
                matches!(draw_res, ink_layer::Drawn::Vector) && !app.audio.is_playing();
            let mut ink_painter = page_painter.clone();
            if chunked_drew_all {
                let selected_ids: Option<rustc_hash::FxHashSet<Uuid>> =
                    has_lasso_strokes.then(|| doc.lasso.stroke_ids.iter().copied().collect());
                crate::engine::ink_chunks::draw_page_vector_pass(
                    &page_painter,
                    page.id,
                    &page.strokes,
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    page_rect.left_top(),
                    px_per_mm,
                    page.theme == crate::model::document::PaperTheme::Dark,
                    &cull_aabb,
                    selected_ids.as_ref(),
                );
            } else {
                match draw_res {
                    ink_layer::Drawn::Tiles { tail_start } => {
                        if tail_start < page.strokes.len() {
                            vis_stroke_scratch.extend(
                                (tail_start..page.strokes.len())
                                    .filter(|i| page.strokes[*i].aabb.intersects(&cull_aabb)),
                            );
                        }
                    }
                    ink_layer::Drawn::Patched { hole } => {
                        ink_painter.shrink_clip_rect(hole);
                        let mm = |p: Pos2| (p - page_rect.min) / px_per_mm;
                        let (from, to) = (mm(hole.min), mm(hole.max));
                        vis_stroke_scratch.extend((0..page.strokes.len()).filter(|&i| {
                            let s = &page.strokes[i];
                            s.aabb.intersects(&cull_aabb)
                                && crate::engine::inkcache::spot(s).is_none_or(|a| {
                                    a.max_x >= from.x
                                        && a.min_x <= to.x
                                        && a.max_y >= from.y
                                        && a.min_y <= to.y
                                })
                        }));
                    }
                    ink_layer::Drawn::Vector => {
                        if page.strokes.len() >= 250 {
                            thread_local! {
                                static LOD_PYRAMID_CACHE: std::cell::RefCell<
                                    rustc_hash::FxHashMap<Uuid, crate::engine::spatial_lod::SpatialLodPyramid>,
                                > = std::cell::RefCell::new(rustc_hash::FxHashMap::default());
                            }
                            let lvl =
                                crate::engine::spatial_lod::LodLevel::from_px_per_mm(px_per_mm);
                            LOD_PYRAMID_CACHE.with(|cell| {
                                let mut map = cell.borrow_mut();
                                if map.len() >= 16 && !map.contains_key(&page.id) {
                                    map.clear();
                                }
                                let pyr = map.entry(page.id).or_default();
                                if pyr.ink_rev != page.ink_rev {
                                    pyr.rebuild(&page.strokes, page.ink_rev);
                                }
                                pyr.query_visible(&cull_aabb, lvl, &mut vis_stroke_scratch);
                            });
                        } else if let Some(qt) =
                            doc.quadtrees.get(page_idx).and_then(|q| q.as_ref())
                        {
                            qt.query(&cull_aabb, &mut vis_stroke_scratch);
                            vis_stroke_scratch.sort_unstable();
                            vis_stroke_scratch.dedup();
                        } else {
                            vis_stroke_scratch.extend(
                                (0..page.strokes.len())
                                    .filter(|&i| page.strokes[i].aabb.intersects(&cull_aabb)),
                            );
                        }
                    }
                }
            }
            let visible_stroke_indices = vis_stroke_scratch.as_slice();
            let use_lod = matches!(draw_res, ink_layer::Drawn::Vector)
                && !ink_blocked
                && px_per_mm < 2.2
                && visible_stroke_indices.len() >= 150;
            // Avoid per-frame FxHashSet heap allocation when <= 8 strokes are lasso-selected.
            let selected_set: Option<rustc_hash::FxHashSet<Uuid>> =
                (!visible_stroke_indices.is_empty() && doc.lasso.stroke_ids.len() > 8)
                    .then(|| doc.lasso.stroke_ids.iter().copied().collect());
            let is_stroke_selected = |id: Uuid| -> bool {
                if !has_lasso_strokes {
                    return false;
                }
                match &selected_set {
                    Some(set) => set.contains(&id),
                    None => doc.lasso.stroke_ids.contains(&id),
                }
            };
            let layers_all_visible =
                doc.notebook.layers.is_empty() && doc.notebook.focus_layer_id.is_none();

            // 4. HIGHLIGHTER UNDERLAY PASS (z_layer == 0, rendered BENEATH opaque ink!)
            for &si in visible_stroke_indices {
                if let Some(stroke) = page.strokes.get(si)
                    && stroke.tool == PenTool::Highlighter
                    && (layers_all_visible
                        || crate::model::layers::is_layer_visible(
                            &doc.notebook.layers,
                            doc.notebook.focus_layer_id,
                            stroke.layer_id,
                        ))
                {
                    let selected = is_stroke_selected(stroke.id);
                    if use_lod && !selected {
                        crate::engine::smoothing::paint_stroke_lod(
                            &ink_painter,
                            stroke,
                            page_rect.left_top(),
                            px_per_mm,
                        );
                    } else {
                        paint_stroke(
                            &ink_painter,
                            stroke,
                            page_rect.left_top(),
                            px_per_mm,
                            selected,
                        );
                    }
                }
            }

            // 5. OPAQUE PEN STROKES PASS (Fountain, Ballpoint, Brush, Pencil)
            let active_audio_pos = if app.audio.is_playing() {
                Some((
                    app.audio.playing_clip_id(),
                    app.audio.playback_position_ms(),
                ))
            } else {
                None
            };
            for &si in visible_stroke_indices {
                if let Some(stroke) = page.strokes.get(si)
                    && stroke.tool != PenTool::Highlighter
                    && (layers_all_visible
                        || crate::model::layers::is_layer_visible(
                            &doc.notebook.layers,
                            doc.notebook.focus_layer_id,
                            stroke.layer_id,
                        ))
                {
                    let selected = is_stroke_selected(stroke.id);
                    let synced_glow = active_audio_pos
                        .and_then(|(cid, pos)| {
                            if cid == stroke.audio_clip_id
                                && let Some(off) = stroke.audio_offset_ms
                            {
                                Some(pos.abs_diff(off) < 1200)
                            } else {
                                None
                            }
                        })
                        .unwrap_or(false);
                    // While a recording plays, use the shared `smart_ink::replay_progress_at_ms` engine
                    // so ink written later in the recording smoothly reveals as the playhead reaches it.
                    let replay_alpha = if app.tools.note_replay_progressive {
                        active_audio_pos.and_then(|(cid_opt, pos)| {
                            let cid = cid_opt?;
                            if stroke.audio_clip_id == Some(cid) {
                                let frac = crate::engine::smart_ink::replay_progress_at_ms(
                                    stroke, cid, pos,
                                );
                                if frac < 0.99 {
                                    let target_a = (48.0
                                        + (f32::from(stroke.color.a) - 48.0).max(0.0) * frac)
                                        .round()
                                        .clamp(48.0, 255.0)
                                        as u8;
                                    return Some(target_a);
                                }
                            }
                            None
                        })
                    } else {
                        None
                    };
                    let paper_bg = page.theme.bg_color();
                    let paper_luma = (77u32 * paper_bg.r as u32
                        + 150u32 * paper_bg.g as u32
                        + 29u32 * paper_bg.b as u32)
                        >> 8;
                    let dark_paper_adapt = paper_luma < 96
                        || app.tools.page_color_mode
                            == crate::model::settings::PageColorMode::InvertDark;
                    if let Some(alpha) = replay_alpha {
                        let mut faint = stroke.clone();
                        faint.color = faint.color.with_alpha(alpha);
                        paint_stroke_uncached(
                            &ink_painter,
                            &faint,
                            page_rect.left_top(),
                            px_per_mm,
                            false,
                        );
                    } else if use_lod && !(selected || synced_glow) {
                        crate::engine::smoothing::paint_stroke_lod(
                            &ink_painter,
                            stroke,
                            page_rect.left_top(),
                            px_per_mm,
                        );
                    } else if dark_paper_adapt {
                        let adapted_col =
                            crate::engine::pdf_outline_ops::adapt_ink_for_dark_paper(stroke.color);
                        if adapted_col != stroke.color {
                            let mut adapted = stroke.clone();
                            adapted.color = adapted_col;
                            paint_stroke_uncached(
                                &ink_painter,
                                &adapted,
                                page_rect.left_top(),
                                px_per_mm,
                                selected || synced_glow,
                            );
                        } else {
                            paint_stroke(
                                &ink_painter,
                                stroke,
                                page_rect.left_top(),
                                px_per_mm,
                                selected || synced_glow,
                            );
                        }
                    } else {
                        paint_stroke(
                            &ink_painter,
                            stroke,
                            page_rect.left_top(),
                            px_per_mm,
                            selected || synced_glow,
                        );
                    }
                }
            }

            // 6. Geometric Vector Shapes
            for shape in &page.shapes {
                if !crate::model::layers::is_layer_visible(
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    shape.layer_id,
                ) {
                    continue;
                }
                let selected =
                    doc.lasso.page_index == page_idx && doc.lasso.shape_ids.contains(&shape.id);
                // Shapes far off screen are not drawn (their handles and outline are within the margin).
                if !selected && !shape.aabb().intersects(&cull_aabb) {
                    continue;
                }
                paint_vector_shape(
                    &page_painter,
                    shape,
                    page_rect.left_top(),
                    px_per_mm,
                    selected,
                );
            }

            // Alignment guides while a selection is being dragged.
            if doc.lasso.page_index == page_idx {
                let o = page_rect.left_top();
                for g in &doc.lasso_guides {
                    let (a, b) = if g.vertical {
                        ((g.at, g.from), (g.at, g.to))
                    } else {
                        ((g.from, g.at), (g.to, g.at))
                    };
                    page_painter.line_segment(
                        [
                            Pos2::new(o.x + a.0 * px_per_mm, o.y + a.1 * px_per_mm),
                            Pos2::new(o.x + b.0 * px_per_mm, o.y + b.1 * px_per_mm),
                        ],
                        egui::Stroke::new(1.0_f32, ACCENT_DANGER.gamma_multiply(0.85)),
                    );
                }
            }

            // 7. Rich Text Boxes (display pass): stacked by z, rotated about their centre.
            let paint_tb = |tb: &TextBox| {
                if !crate::model::layers::is_layer_visible(
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    tb.layer_id,
                ) {
                    return;
                }
                if doc.active_text_box_id == Some(tb.id) {
                    return;
                }
                let r = Rect::from_min_size(
                    Pos2::new(
                        page_rect.left() + tb.x * px_per_mm,
                        page_rect.top() + tb.y * px_per_mm,
                    ),
                    Vec2::new(tb.width * px_per_mm, tb.height * px_per_mm),
                );
                let ink = crate::engine::smoothing::ink_color(tb.color).to_egui();
                textbox::paint_zoom_stable_textbox(ui, &page_painter, tb, r, px_per_mm, ink);
                if !tb.comments.is_empty() {
                    let d = crate::model::boxes::rot(
                        (r.width() * 0.5 - 6.0, -r.height() * 0.5 + 6.0),
                        tb.rotation_deg,
                    );
                    page_painter.circle_filled(
                        Pos2::new(r.center().x + d.0, r.center().y + d.1),
                        (1.4 * px_per_mm).clamp(2.0, 5.0),
                        accent_color(),
                    );
                }
            };
            if page.text_boxes.len() <= 1 {
                if let Some(tb) = page.text_boxes.first() {
                    paint_tb(tb);
                }
            } else {
                let mut order: Vec<&TextBox> = page.text_boxes.iter().collect();
                order.sort_by_key(|t| t.z);
                for tb in order {
                    paint_tb(tb);
                }
            }

            // 8. Sticky Notes (display pass)
            let sn_pad = (1.6 * px_per_mm).max(0.5);
            for sn in &page.sticky_notes {
                if !crate::model::layers::is_layer_visible(
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    sn.layer_id,
                ) {
                    continue;
                }
                let is_editing = doc.active_sticky_id == Some(sn.id);
                if !is_editing {
                    let r = Rect::from_min_size(
                        Pos2::new(
                            page_rect.left() + sn.x * px_per_mm,
                            page_rect.top() + sn.y * px_per_mm,
                        ),
                        Vec2::new(sn.width * px_per_mm, sn.height * px_per_mm),
                    );
                    page_painter.rect_filled(
                        r.translate(Vec2::new(1.5, 2.5)),
                        CornerRadius::same(4),
                        Color32::from_black_alpha(55),
                    );
                    page_painter.rect_filled(r, CornerRadius::same(4), sn.color.to_egui());
                    let font_px = (10.5 * 0.3527 * px_per_mm).clamp(1.5, 96.0);
                    let sn_col = Color32::from_rgb(32, 32, 38);
                    let sn_clip =
                        page_painter.with_clip_rect(r.intersect(page_painter.clip_rect()));
                    let mut body_top = r.top() + sn_pad;
                    if !sn.title.trim().is_empty() {
                        let title_px = (font_px * 1.05).clamp(2.0, 96.0);
                        let t_galley = ui.fonts_mut(|f| {
                            f.layout(
                                sn.title.clone(),
                                FontId::new(title_px, semibold_family()),
                                sn_col,
                                (r.width() - 2.0 * sn_pad).max(1.0),
                            )
                        });
                        let th = t_galley.size().y;
                        sn_clip.galley(Pos2::new(r.left() + sn_pad, body_top), t_galley, sn_col);
                        body_top += th + (1.0 * px_per_mm).max(2.0);
                        sn_clip.hline(
                            (r.left() + sn_pad)..=(r.right() - sn_pad),
                            body_top - 1.0,
                            EguiStroke::new(0.8_f32, sn_col.gamma_multiply(0.22)),
                        );
                    }
                    let galley = ui.fonts_mut(|f| {
                        f.layout(
                            sn.text.clone(),
                            FontId::proportional(font_px),
                            sn_col,
                            (r.width() - 2.0 * sn_pad).max(1.0),
                        )
                    });
                    sn_clip.galley(Pos2::new(r.left() + sn_pad, body_top), galley, sn_col);
                    // Render clipped handwritten ink strokes inside the sticky note card.
                    for s in &sn.strokes {
                        if s.samples.len() >= 2 {
                            let pts: Vec<Pos2> = s
                                .samples
                                .iter()
                                .map(|pt| {
                                    Pos2::new(
                                        r.left() + pt.x * px_per_mm,
                                        r.top() + pt.y * px_per_mm,
                                    )
                                })
                                .collect();
                            sn_clip.add(egui::Shape::line(
                                pts,
                                EguiStroke::new(
                                    (s.base_width_mm * px_per_mm).max(1.0),
                                    s.color.to_egui(),
                                ),
                            ));
                        }
                    }
                    if !sn.comments.is_empty() {
                        page_painter.circle_filled(
                            Pos2::new(
                                r.right() - (2.0 * px_per_mm).clamp(2.5, 7.0),
                                r.bottom() - (2.0 * px_per_mm).clamp(2.5, 7.0),
                            ),
                            (1.6 * px_per_mm).clamp(2.0, 6.0),
                            Color32::from_rgb(40, 88, 165),
                        );
                    }
                }
            }

            // 9. Study Occlusion Tape Strips
            for strip in &page.tape_strips {
                if !crate::model::layers::is_layer_visible(
                    &doc.notebook.layers,
                    doc.notebook.focus_layer_id,
                    strip.layer_id,
                ) {
                    continue;
                }
                if strip.points.len() < 2 {
                    continue;
                }
                let pts: Vec<Pos2> = strip
                    .points
                    .iter()
                    .map(|&(x, y)| {
                        Pos2::new(
                            page_rect.left() + x * px_per_mm,
                            page_rect.top() + y * px_per_mm,
                        )
                    })
                    .collect();
                let w_px = (strip.width_mm * px_per_mm).max(1.0);
                if strip.revealed {
                    // Translucent ghost fill + crisp outline border so you can tap inside to re-cover
                    let ghost = strip.color.with_alpha(42).to_egui();
                    let outline = strip.color.with_alpha(190).to_egui();
                    page_painter.add(EguiShape::line(pts.clone(), EguiStroke::new(w_px, ghost)));
                    page_painter.add(EguiShape::line(pts, EguiStroke::new(1.5_f32, outline)));
                } else {
                    let base = strip.color.to_egui();
                    page_painter.add(EguiShape::line(pts.clone(), EguiStroke::new(w_px, base)));
                    // Render decorative Study Tape pattern overlay (Dots, Waves, Checkers, Stars, Hearts)
                    use crate::model::ink::TapePattern;
                    if strip.pattern != TapePattern::Solid && pts.len() >= 2 {
                        let accent = Color32::from_rgba_unmultiplied(255, 255, 255, 165);
                        let step_px = (w_px * 1.15).max(8.0);
                        let mut acc = 0.0_f32;
                        for w in pts.windows(2) {
                            let seg = w[1] - w[0];
                            let len = seg.length();
                            if len < 0.5 {
                                continue;
                            }
                            let dir = seg / len;
                            let nrm = Vec2::new(-dir.y, dir.x);
                            let mut d = step_px - acc;
                            while d <= len {
                                let p = w[0] + dir * d;
                                match strip.pattern {
                                    TapePattern::Dots => {
                                        page_painter.circle_filled(
                                            p,
                                            (w_px * 0.18).max(1.5),
                                            accent,
                                        );
                                    }
                                    TapePattern::Waves => {
                                        let a = p - dir * (step_px * 0.35) + nrm * (w_px * 0.2);
                                        let b = p + dir * (step_px * 0.35) - nrm * (w_px * 0.2);
                                        page_painter
                                            .line_segment([a, b], EguiStroke::new(1.4_f32, accent));
                                    }
                                    TapePattern::Checkers => {
                                        let r = Rect::from_center_size(
                                            p,
                                            Vec2::splat((w_px * 0.42).max(3.0)),
                                        );
                                        page_painter.rect_filled(r, 0.0, accent);
                                    }
                                    TapePattern::Stars => {
                                        page_painter.text(
                                            p,
                                            Align2::CENTER_CENTER,
                                            "★",
                                            FontId::proportional((w_px * 0.65).clamp(7.0, 18.0)),
                                            accent,
                                        );
                                    }
                                    TapePattern::Hearts => {
                                        page_painter.text(
                                            p,
                                            Align2::CENTER_CENTER,
                                            "♥",
                                            FontId::proportional((w_px * 0.65).clamp(7.0, 18.0)),
                                            accent,
                                        );
                                    }
                                    TapePattern::Solid => {}
                                }
                                d += step_px;
                            }
                            acc = (acc + len) % step_px;
                        }
                    }
                }
            }
        } // end show_annotations

        // Render non-destructive visual page crop frame & dim cropped margin strips when set.
        if let Some([cl, ct, cr, cb]) = page.crop_margins_mm {
            let crop_r = Rect::from_min_max(
                Pos2::new(
                    (page_rect.left() + cl * px_per_mm).min(page_rect.right() - 8.0),
                    (page_rect.top() + ct * px_per_mm).min(page_rect.bottom() - 8.0),
                ),
                Pos2::new(
                    (page_rect.right() - cr * px_per_mm).max(page_rect.left() + 8.0),
                    (page_rect.bottom() - cb * px_per_mm).max(page_rect.top() + 8.0),
                ),
            );
            let dim = Color32::from_black_alpha(70);
            page_painter.rect_filled(
                Rect::from_min_max(page_rect.min, Pos2::new(page_rect.right(), crop_r.top())),
                0.0,
                dim,
            );
            page_painter.rect_filled(
                Rect::from_min_max(Pos2::new(page_rect.left(), crop_r.bottom()), page_rect.max),
                0.0,
                dim,
            );
            page_painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(page_rect.left(), crop_r.top()),
                    Pos2::new(crop_r.left(), crop_r.bottom()),
                ),
                0.0,
                dim,
            );
            page_painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(crop_r.right(), crop_r.top()),
                    Pos2::new(page_rect.right(), crop_r.bottom()),
                ),
                0.0,
                dim,
            );
            page_painter.rect_stroke(
                crop_r,
                0.0,
                EguiStroke::new(1.0_f32, accent_color().gamma_multiply(0.65)),
                egui::StrokeKind::Inside,
            );
        }

        super::selection_tools::paint_page_markups_and_links(
            &page_painter,
            page_idx,
            page,
            (&doc.notebook.layers, doc.notebook.focus_layer_id),
            (page_rect, px_per_mm),
            app,
        );

        // The marks stay after the search panel is closed, until the query is cleared: you can read the page.
        if !doc.doc_search_query.is_empty() && !doc.doc_search_hits.is_empty() {
            let ac = accent_color();
            let focus_pulse = super::super::motion::spring_to(
                ctx,
                egui::Id::unique(("search_hit_pop", doc.notebook.id, doc.doc_search_idx)),
                1.0,
                0.24,
                0.68,
            );
            for (hi, hit) in doc.doc_search_hits.iter().enumerate() {
                if hit.page_index != page_idx {
                    continue;
                }
                if let Some([x0, y0, x1, y1]) = hit.rect_mm {
                    let hr = Rect::from_min_max(
                        Pos2::new(
                            page_rect.left() + x0 * px_per_mm,
                            page_rect.top() + y0 * px_per_mm,
                        ),
                        Pos2::new(
                            page_rect.left() + x1 * px_per_mm,
                            page_rect.top() + y1 * px_per_mm,
                        ),
                    )
                    .expand(1.5);
                    let active = hi == doc.doc_search_idx;
                    if active {
                        let pop_r = hr.expand(1.0 + 1.5 * focus_pulse);
                        page_painter.rect_filled(
                            pop_r,
                            CornerRadius::same(4),
                            ac.gamma_multiply(0.32),
                        );
                        page_painter.rect_stroke(
                            pop_r,
                            CornerRadius::same(4),
                            EguiStroke::new(2.2_f32, ac),
                            egui::StrokeKind::Outside,
                        );
                    } else {
                        page_painter.rect_filled(
                            hr,
                            CornerRadius::same(4),
                            ac.gamma_multiply(0.18),
                        );
                        page_painter.rect_stroke(
                            hr,
                            CornerRadius::same(4),
                            EguiStroke::new(1.1_f32, ac.gamma_multiply(0.65)),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
        }

        super::spline::paint_draft(
            &page_painter,
            &app.tools,
            page,
            page_rect,
            px_per_mm,
            pointer_pos,
        );

        // 10. Live In-Progress Stroke / Shape / Tape Preview
        if let Some(cap) = &app.active_capture
            && cap.page_index == page_idx
        {
            if let Some(snapped) = &cap.snapped_shape {
                paint_vector_shape(
                    &page_painter,
                    snapped,
                    page_rect.left_top(),
                    px_per_mm,
                    true,
                );
            } else if app.tools.active_tool == ActiveTool::Shapes
                && app.tools.shape_kind != ShapeKind::Spline
                && cap.samples.len() >= 2
                && let (Some(&first), Some(&last)) = (cap.samples.first(), cap.samples.last())
            {
                let preview_shape = if app.tools.shape_kind == ShapeKind::Connector {
                    crate::model::connectors::preview(
                        page,
                        (first.x, first.y),
                        (last.x, last.y),
                        app.tools.connector_route,
                        app.tools.connector_heads,
                        app.tools.active_pen_color(),
                        app.tools.active_pen_width(),
                    )
                } else {
                    make_shape_from_drag(
                        app.tools.shape_kind,
                        (first.x, first.y),
                        (last.x, last.y),
                        app.tools.active_pen_color(),
                        app.tools.shape_fill,
                        app.tools.active_pen_width(),
                    )
                };
                paint_vector_shape(
                    &page_painter,
                    &preview_shape,
                    page_rect.left_top(),
                    px_per_mm,
                    false,
                );
            } else if app.tools.active_tool == ActiveTool::Tape && cap.samples.len() >= 2 {
                let pts: Vec<Pos2> = cap
                    .samples
                    .iter()
                    .map(|s| {
                        Pos2::new(
                            page_rect.left() + s.x * px_per_mm,
                            page_rect.top() + s.y * px_per_mm,
                        )
                    })
                    .collect();
                page_painter.add(EguiShape::line(
                    pts,
                    EguiStroke::new(
                        (app.tools.tape_width_mm * px_per_mm).max(1.0),
                        app.tools.tape_color.to_egui(),
                    ),
                ));
            } else if !cap.samples.is_empty() {
                let (tool, color, width) = if app.tools.active_tool == ActiveTool::Highlighter {
                    (
                        PenTool::Highlighter,
                        app.tools.active_hl_color(),
                        app.tools.active_hl_width(),
                    )
                } else {
                    (
                        app.tools.pen_profile,
                        app.tools.active_pen_color(),
                        app.tools.active_pen_width(),
                    )
                };
                // Zero-clone real-time handwriting preview: pass `&cap.samples` directly plus
                // one optional predicted nib sample so ink sits instantaneously under the stylus.
                let predicted = if app.pen_input.session.in_contact
                    && let Some(pred) = app.pen_input.session.predicted()
                    && let Some(last) = cap.samples.last().copied()
                {
                    let (px, py) = (
                        (pred.x - page_rect.left()) / px_per_mm,
                        (pred.y - page_rect.top()) / px_per_mm,
                    );
                    let (pdx, pdy) = (px - last.x, py - last.y);
                    (px.is_finite() && py.is_finite() && pdx * pdx + pdy * pdy > 0.0025).then_some(
                        crate::model::ink::StrokeSample {
                            x: px,
                            y: py,
                            timestamp_ms: last.timestamp_ms
                                + app.pen_input.session.cfg.predict_ms as u64,
                            ..last
                        },
                    )
                } else {
                    crate::engine::stylus_predict::predict_next_sample(&cap.samples, 10.0)
                };
                let _t = crate::perf::scope(crate::perf::Metric::LivePreview);
                let crate::ui::state::BrushChoice::Builtin(pencil_grade) = app.tools.brush_choice;
                let brush_id = (tool == PenTool::Pencil && app.tools.procreate_pen)
                    .then_some(app.tools.procreate_brush)
                    .flatten()
                    .filter(|id| crate::model::brushes::contains(*id));
                let filled = app.tools.pen_fill && tool != PenTool::Highlighter;
                let dashed = app.tools.pen_dash != crate::model::ink::DashStyle::Solid;
                if filled || dashed {
                    let mut live = crate::model::ink::Stroke::new(
                        tool,
                        color,
                        width,
                        cap.samples.iter().copied().chain(predicted).collect(),
                    );
                    live.dash = app.tools.pen_dash;
                    live.fill = if filled { app.tools.pen_fill_alpha } else { 0 };
                    crate::engine::smoothing::paint_live_style(
                        &page_painter,
                        &live,
                        page_rect.left_top(),
                        px_per_mm,
                    );
                }
                if !dashed {
                    crate::engine::smoothing::paint_live_samples_fast(
                        &page_painter,
                        &cap.samples,
                        predicted,
                        tool,
                        color,
                        width,
                        pencil_grade,
                        brush_id,
                        page_rect.left_top(),
                        px_per_mm,
                    );
                }
            }
        }

        // 11. Active Lasso Polygon & Bounding Box
        if !doc.lasso_polygon.is_empty() && doc.active_page == page_idx {
            let pts: Vec<Pos2> = doc
                .lasso_polygon
                .iter()
                .map(|&(x, y)| {
                    Pos2::new(
                        page_rect.left() + x * px_per_mm,
                        page_rect.top() + y * px_per_mm,
                    )
                })
                .collect();
            page_painter.add(EguiShape::line(
                pts,
                EguiStroke::new(1.6_f32, accent_color()),
            ));
        }
        // A single selected text box, sticky note, or image has its own dedicated handles instead.
        let single_text = doc.lasso.text_ids.len() == 1
            && doc.lasso.stroke_ids.is_empty()
            && doc.lasso.shape_ids.is_empty()
            && doc.lasso.sticky_ids.is_empty()
            && doc.lasso.image_ids.is_empty();
        let single_sticky = doc.lasso.sticky_ids.len() == 1
            && doc.lasso.stroke_ids.is_empty()
            && doc.lasso.shape_ids.is_empty()
            && doc.lasso.text_ids.is_empty()
            && doc.lasso.image_ids.is_empty();
        let single_image = doc.lasso.image_ids.len() == 1
            && doc.lasso.stroke_ids.is_empty()
            && doc.lasso.shape_ids.is_empty()
            && doc.lasso.text_ids.is_empty()
            && doc.lasso.sticky_ids.is_empty();
        if doc.lasso.page_index == page_idx
            && !single_text
            && !single_sticky
            && !single_image
            && let Some(bounds) = doc.lasso.bounds
        {
            let b_rect = Rect::from_min_max(
                Pos2::new(
                    page_rect.left() + bounds.min_x * px_per_mm,
                    page_rect.top() + bounds.min_y * px_per_mm,
                ),
                Pos2::new(
                    page_rect.left() + bounds.max_x * px_per_mm,
                    page_rect.top() + bounds.max_y * px_per_mm,
                ),
            );
            page_painter.rect_stroke(
                b_rect.expand(4.0),
                CornerRadius::same(4),
                EguiStroke::new(1.8_f32, accent_color()),
                egui::StrokeKind::Outside,
            );
            // Corner handles
            for corner in [
                b_rect.left_top(),
                b_rect.right_top(),
                b_rect.left_bottom(),
                b_rect.right_bottom(),
            ] {
                page_painter.circle_filled(corner, 5.0, Color32::WHITE);
                page_painter.circle_stroke(corner, 5.0, EguiStroke::new(1.6_f32, accent_color()));
            }
        }

        // 12. Zoom Window Viewfinder Frame overlay on main page
        if app.zoom_window.open
            && app.zoom_window.page_index == page_idx
            && !app.split_ui.presentation_mode
        {
            let z = &app.zoom_window;
            let zr = Rect::from_min_size(
                Pos2::new(
                    page_rect.left() + z.box_x_mm * px_per_mm,
                    page_rect.top() + z.box_y_mm * px_per_mm,
                ),
                Vec2::new(z.box_w_mm * px_per_mm, z.box_h_mm * px_per_mm),
            );
            page_painter.rect_filled(
                zr,
                CornerRadius::same(4),
                crate::ui::theme::accent_color().gamma_multiply(0.10),
            );
            page_painter.rect_stroke(
                zr,
                CornerRadius::same(4),
                EguiStroke::new(2.0_f32, accent_color()),
                egui::StrokeKind::Outside,
            );
        }

        // 13b. Graphical Music Staves & Chemistry Molecule Diagrams (C022/G047)
        for obj in &page.canvas_notations {
            if !crate::model::layers::is_layer_visible(
                &doc.notebook.layers,
                doc.notebook.focus_layer_id,
                obj.layer_id,
            ) {
                continue;
            }
            let r = Rect::from_min_size(
                Pos2::new(
                    page_rect.left() + obj.x * px_per_mm,
                    page_rect.top() + obj.y * px_per_mm,
                ),
                Vec2::new(obj.width * px_per_mm, obj.height * px_per_mm),
            );
            page_painter.rect_filled(r, 6.0, Color32::from_rgba_unmultiplied(255, 255, 255, 232));
            page_painter.rect_stroke(
                r,
                6.0,
                EguiStroke::new(1.0_f32, border_subtle()),
                egui::StrokeKind::Inside,
            );
            let obj_painter = page_painter.with_clip_rect(r.intersect(page_painter.clip_rect()));
            match &obj.kind {
                crate::model::document::CanvasNotationKind::MusicStaff(staff) => {
                    let ink = Color32::from_rgb(28, 28, 32);
                    let pad_x = (r.width() * 0.06).max(2.0);
                    let line_gap = (r.height() * 0.11).clamp(1.5, 14.0);
                    let top_line = r.center().y - line_gap * 2.0;
                    let stroke_w = (line_gap * 0.16).clamp(0.6, 1.4);
                    for i in 0..5 {
                        let y = top_line + i as f32 * line_gap;
                        obj_painter.line_segment(
                            [
                                Pos2::new(r.left() + pad_x, y),
                                Pos2::new(r.right() - pad_x, y),
                            ],
                            EguiStroke::new(stroke_w, ink),
                        );
                    }
                    let clef_txt = match staff.clef {
                        crate::engine::notation::Clef::Treble => "𝄞",
                        crate::engine::notation::Clef::Bass => "𝄢",
                        crate::engine::notation::Clef::Alto => "𝄡",
                    };
                    obj_painter.text(
                        Pos2::new(
                            r.left() + pad_x + (3.0 * px_per_mm).max(2.0),
                            top_line + line_gap * 2.0,
                        ),
                        Align2::CENTER_CENTER,
                        clef_txt,
                        FontId::proportional((line_gap * 3.2).clamp(4.0, 36.0)),
                        ink,
                    );
                    let n_notes = staff.notes.len().max(1) as f32;
                    let lead_x = (8.0 * px_per_mm).max(4.0);
                    let usable_w = (r.width() - pad_x * 2.0 - lead_x).max(4.0);
                    for (ni, note) in staff.notes.iter().enumerate() {
                        let nx =
                            r.left() + pad_x + lead_x + ((ni as f32 + 0.5) / n_notes) * usable_w;
                        let diatonic = match note.step {
                            crate::engine::notation::PitchStep::C => 0,
                            crate::engine::notation::PitchStep::D => 1,
                            crate::engine::notation::PitchStep::E => 2,
                            crate::engine::notation::PitchStep::F => 3,
                            crate::engine::notation::PitchStep::G => 4,
                            crate::engine::notation::PitchStep::A => 5,
                            crate::engine::notation::PitchStep::B => 6,
                        } + i32::from(note.octave) * 7;
                        // E4 (diatonic 30) sits on bottom line (top_line + 4 * line_gap)
                        let steps_above_e4 = (diatonic - 30) as f32;
                        let ny = (top_line + 4.0 * line_gap) - steps_above_e4 * (line_gap * 0.5);
                        let nr = (line_gap * 0.42).clamp(1.2, 6.0);
                        let hollow = matches!(
                            note.duration,
                            crate::engine::notation::NoteDuration::Whole
                                | crate::engine::notation::NoteDuration::Half
                        );
                        if hollow {
                            obj_painter.circle_stroke(
                                Pos2::new(nx, ny),
                                nr,
                                EguiStroke::new((stroke_w * 1.4).max(0.8), ink),
                            );
                        } else {
                            obj_painter.circle_filled(Pos2::new(nx, ny), nr, ink);
                        }
                        if note.duration != crate::engine::notation::NoteDuration::Whole {
                            obj_painter.line_segment(
                                [
                                    Pos2::new(nx + nr, ny),
                                    Pos2::new(nx + nr, ny - line_gap * 2.8),
                                ],
                                EguiStroke::new(stroke_w * 1.2, ink),
                            );
                        }
                        if note.alter != 0 {
                            let acc = if note.alter > 0 { "♯" } else { "♭" };
                            obj_painter.text(
                                Pos2::new(nx - nr * 2.0, ny),
                                Align2::CENTER_CENTER,
                                acc,
                                FontId::proportional((line_gap * 1.3).clamp(3.0, 18.0)),
                                ink,
                            );
                        }
                    }
                }
                crate::model::document::CanvasNotationKind::ChemMolecule {
                    title,
                    atoms,
                    bonds,
                } => {
                    let ink = Color32::from_rgb(28, 32, 42);
                    obj_painter.text(
                        Pos2::new(
                            r.left() + (2.0 * px_per_mm).max(1.5),
                            r.top() + (2.0 * px_per_mm).max(1.5),
                        ),
                        Align2::LEFT_TOP,
                        title,
                        FontId::proportional((3.0 * px_per_mm).clamp(2.0, 18.0)),
                        text_muted(),
                    );
                    let pos_of = |a: &crate::model::document::ChemAtomNode| {
                        Pos2::new(r.left() + r.width() * a.nx, r.top() + r.height() * a.ny)
                    };
                    let bond_off = (0.65 * px_per_mm).clamp(0.8, 3.0);
                    let bond_w = (0.4 * px_per_mm).clamp(0.7, 1.8);
                    for bond in bonds {
                        if let (Some(a), Some(b)) = (atoms.get(bond.a), atoms.get(bond.b)) {
                            let (pa, pb) = (pos_of(a), pos_of(b));
                            let dir = pb - pa;
                            let len = dir.length().max(1.0);
                            let perp = Vec2::new(-dir.y / len, dir.x / len) * bond_off;
                            match bond.order {
                                2 => {
                                    obj_painter.line_segment(
                                        [pa + perp, pb + perp],
                                        EguiStroke::new(bond_w, ink),
                                    );
                                    obj_painter.line_segment(
                                        [pa - perp, pb - perp],
                                        EguiStroke::new(bond_w, ink),
                                    );
                                }
                                3 => {
                                    obj_painter
                                        .line_segment([pa, pb], EguiStroke::new(bond_w * 0.9, ink));
                                    obj_painter.line_segment(
                                        [pa + perp * 1.4, pb + perp * 1.4],
                                        EguiStroke::new(bond_w * 0.9, ink),
                                    );
                                    obj_painter.line_segment(
                                        [pa - perp * 1.4, pb - perp * 1.4],
                                        EguiStroke::new(bond_w * 0.9, ink),
                                    );
                                }
                                _ => {
                                    obj_painter
                                        .line_segment([pa, pb], EguiStroke::new(bond_w, ink));
                                }
                            }
                        }
                    }
                    let atom_r = (2.6 * px_per_mm).clamp(2.5, 12.0);
                    let atom_font = (3.3 * px_per_mm).clamp(2.5, 16.0);
                    for atom in atoms {
                        let p = pos_of(atom);
                        obj_painter.circle_filled(p, atom_r, Color32::WHITE);
                        obj_painter.text(
                            p,
                            Align2::CENTER_CENTER,
                            &atom.symbol,
                            FontId::proportional(atom_font),
                            ink,
                        );
                    }
                }
            }
        }

        // 13c. Interactive Smart Paper Form Fields (C023/G048)
        for sf in &page.smart_fields {
            let r = Rect::from_min_size(
                Pos2::new(
                    page_rect.left() + sf.x * px_per_mm,
                    page_rect.top() + sf.y * px_per_mm,
                ),
                Vec2::new(sf.width * px_per_mm, sf.height * px_per_mm),
            );
            page_painter.rect_filled(r, 6.0, Color32::from_rgba_unmultiplied(245, 247, 252, 225));
            page_painter.rect_stroke(
                r,
                6.0,
                EguiStroke::new(1.0_f32, accent_color().gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
            let txt = match &sf.kind {
                crate::model::document::SmartFieldKind::Checkbox { checked } => {
                    format!("{} {}", if *checked { "☑" } else { "☐" }, sf.label)
                }
                crate::model::document::SmartFieldKind::TextInput { value } => {
                    if value.is_empty() {
                        format!("{}: ___", sf.label)
                    } else {
                        format!("{}: {value}", sf.label)
                    }
                }
                crate::model::document::SmartFieldKind::DateField { iso_date } => {
                    format!("📅 {}: {}", sf.label, iso_date)
                }
                crate::model::document::SmartFieldKind::StudyTimer {
                    target_secs,
                    elapsed_secs,
                    running,
                } => {
                    let rem = target_secs.saturating_sub(*elapsed_secs);
                    format!(
                        "{} {}: {:02}:{:02}",
                        if *running { "⏱" } else { "⏸" },
                        sf.label,
                        rem / 60,
                        rem % 60
                    )
                }
            };
            let sf_clip = page_painter.with_clip_rect(r.intersect(page_painter.clip_rect()));
            sf_clip.text(
                Pos2::new(r.left() + (2.0 * px_per_mm).max(1.5), r.center().y),
                Align2::LEFT_CENTER,
                txt,
                FontId::proportional((3.2 * px_per_mm).clamp(2.0, 20.0)),
                Color32::from_rgb(28, 30, 38),
            );
            if interactive_primary
                && response.clicked_by(egui::PointerButton::Primary)
                && pointer_pos.is_some_and(|p| r.contains(p))
            {
                clicked_smart_field = Some((page_idx, sf.id));
            }
        }

        // 13. Interactive Straightedge Ruler & Protractor overlays
        if app.ruler.visible && doc.active_page == page_idx {
            paint_ruler(&page_painter, &app.ruler, page_rect.left_top(), px_per_mm);
        }
        if app.tools.show_annotations {
            super::measurement_tools::paint_measurements(
                &page_painter,
                &doc.notebook,
                page,
                page_idx,
                page_rect,
                px_per_mm,
                app,
            );
        }
        super::document_tools::paint_watermarks(&page_painter, page, page_rect, px_per_mm, true);
        super::document_tools::paint_redactions(
            &page_painter,
            page,
            page_idx,
            page_rect,
            px_per_mm,
            app,
        );
        if doc.active_page == page_idx {
            if app.protractor.visible {
                super::measurement_tools::paint_protractor(
                    &page_painter,
                    &app.protractor,
                    page_rect.left_top(),
                    px_per_mm,
                );
            }
            super::measurement_tools::paint_snap_reticle(
                &page_painter,
                app.last_snap,
                page_rect.left_top(),
                px_per_mm,
            );
        }

        // 14. Laser Pointer Trail (configurable fade & Standard / WhiteburnGlow style)
        paint_laser_trail_styled(
            &page_painter,
            &app.laser_trail,
            page_idx,
            page_rect.left_top(),
            px_per_mm,
            (
                app.tools.laser_mode,
                app.tools.laser_color.to_egui(),
                app.tools.laser_style,
            ),
            app.tools.laser_fade_secs,
        );

        // Eraser / Pen visual cursor reticle
        if interactive_primary
            && app.tools.active_tool == ActiveTool::Eraser
            && app.demo.is_none()
            && let Some(pos) = pointer_pos
            && vis.contains(pos)
        {
            let rad_px = (app.tools.active_eraser_radius() * px_per_mm).max(4.0);
            page_painter.circle_stroke(
                pos,
                rad_px,
                EguiStroke::new(1.5_f32, Color32::from_rgb(235, 86, 78)),
            );
        } else if interactive_primary
            && app.tools.show_hover_preview
            && matches!(
                app.tools.active_tool,
                ActiveTool::Pen | ActiveTool::Highlighter | ActiveTool::Shapes
            )
            && let Some(pos) = pointer_pos
            && vis.contains(pos)
        {
            use crate::ui::state::PenCursorStyle as C;
            let (w_mm, col) = if app.tools.active_tool == ActiveTool::Highlighter {
                (
                    app.tools.active_hl_width(),
                    app.tools.active_hl_color().to_egui(),
                )
            } else {
                (
                    app.tools.active_pen_width(),
                    app.tools.active_pen_color().to_egui(),
                )
            };
            let ink_col = col.gamma_multiply(0.85);
            match app.tools.pen_cursor_style {
                C::Circle => {
                    let r = (w_mm * 0.5 * px_per_mm).clamp(2.5, 28.0);
                    page_painter.circle_stroke(
                        pos,
                        r + 0.8,
                        EguiStroke::new(1.0_f32, Color32::WHITE.gamma_multiply(0.55)),
                    );
                    page_painter.circle_stroke(pos, r, EguiStroke::new(1.2_f32, ink_col));
                }
                C::Dot => {
                    let r = (w_mm * 0.5 * px_per_mm).clamp(2.0, 12.0);
                    page_painter.circle_filled(pos, r, ink_col);
                }
                C::Crosshair => {
                    let arm = 5.5_f32;
                    let stroke = EguiStroke::new(1.2_f32, ink_col);
                    page_painter.line_segment(
                        [Pos2::new(pos.x - arm, pos.y), Pos2::new(pos.x + arm, pos.y)],
                        stroke,
                    );
                    page_painter.line_segment(
                        [Pos2::new(pos.x, pos.y - arm), Pos2::new(pos.x, pos.y + arm)],
                        stroke,
                    );
                }
                C::System => {}
            }
        }

        // Check click on Occlusion Tape strip or Audio-Synced Stroke
        if interactive_primary
            && response.clicked()
            && let Some(pos) = pointer_pos
            && vis.contains(pos)
        {
            let x_mm = (pos.x - page_rect.left()) / px_per_mm;
            let y_mm = (pos.y - page_rect.top()) / px_per_mm;

            // Tap occlusion tape to reveal/hide unless currently drawing with Tape tool
            for strip in &page.tape_strips {
                if strip.contains_point(x_mm, y_mm) {
                    clicked_tape_toggle = Some((page_idx, strip.id));
                    break;
                }
            }

            // Tap custom page/external hyperlink (triggers page jump or external-URL confirmation)
            if clicked_tape_toggle.is_none() && app.tools.active_tool != ActiveTool::Hyperlink {
                for hl in &page.hyperlinks {
                    if x_mm >= hl.rect_mm[0]
                        && x_mm <= hl.rect_mm[2]
                        && y_mm >= hl.rect_mm[1]
                        && y_mm <= hl.rect_mm[3]
                    {
                        clicked_hyperlink = Some(hl.target.clone());
                        break;
                    }
                }
            }

            // Tap audio-synced stroke while audio playback is active (or Alt+click) via shared Smart Ink engine.
            if app.audio.playing_clip_id().is_some() || alt_held {
                clicked_audio_stroke =
                    crate::engine::smart_ink::stroke_audio_target(&page.strokes, (x_mm, y_mm), 3.5);
            }
        }
    }

    crate::engine::smoothing::set_dark_ink(false);
    // The leaf that is turned next is ready before a finger is on it.
    if scroll_dir == ScrollDirection::Horizontal && doc_kind != DocumentKind::Whiteboard {
        let doc = &app.open_docs[tab_idx];
        let (layout, count) = (doc.notebook.layout_mode, doc.notebook.pages.len());
        let next = [true, false].into_iter().filter_map(|forward| {
            let (a, b) = layout.spread(layout.turned(doc.active_page, count, forward)?, count);
            Some([Some(a), b])
        });
        let next: Vec<usize> = next.flatten().flatten().collect();
        for page in next {
            let doc = &mut app.open_docs[tab_idx];
            if doc.page_is_ready(page) {
                let (w, h) = doc.notebook.pages[page].effective_dimensions_mm();
                let size = Vec2::new(w, h) * px_per_mm;
                prepare_page(ctx, app, tab_idx, page, size, px_per_mm);
            }
        }
    }
    if let Some(turn) = &turn {
        marks.push(next_shape());
        turn.paint(&painter, &marks, paper);
    }

    if interactive_primary
        && (app.compass.active || app.set_square.active)
        && let Some(active_p) = app.open_docs.get(tab_idx).map(|d| d.active_page)
        && let Some((_, active_rect)) = page_rects.iter().find(|(pi, _)| *pi == active_p)
    {
        super::instruments::show_drafting_instruments(
            ui,
            app,
            tab_idx,
            active_p,
            *active_rect,
            px_per_mm,
        );
    }

    // Apply clicked custom Hyperlink (internal page jump OR mandatory security confirmation for external URL)
    if let Some(target) = clicked_hyperlink {
        match target {
            crate::model::ink::HyperlinkTarget::Page(target_p) => {
                if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                    let max_p = doc.notebook.pages.len().saturating_sub(1);
                    doc.go_to_page(target_p.min(max_p));
                }
            }
            crate::model::ink::HyperlinkTarget::ExternalUrl(url) => {
                app.pending_external_url = Some(url);
            }
        }
    }

    // Single-clicked image selects it so rotate / maximize / minimize / scale handles appear immediately.
    if let Some((p_idx, img_id, bounds)) = clicked_image_select
        && double_clicked_image.is_none()
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
    {
        doc.active_text_box_id = None;
        doc.active_sticky_id = None;
        doc.lasso = crate::engine::lasso::LassoSelection {
            page_index: p_idx,
            image_ids: vec![img_id],
            bounds: Some(bounds),
            ..Default::default()
        };
    }

    // Double-clicked image opens LaTeX re-editor (if generated equation) or interactive UV Cropper
    if let Some((p_idx, img_id, latex_src, cur_uv)) = double_clicked_image
        && !crate::ui::molecule::change(app, p_idx, img_id)
    {
        if let Some(src) = latex_src {
            app.media_modals.latex_input = src;
            app.media_modals.latex_error = None;
            app.media_modals.editing_latex_image = Some((p_idx, img_id));
            app.media_modals.latex_open = true;
        } else {
            app.crop_image_target = Some((p_idx, img_id, cur_uv.unwrap_or([0.0, 0.0, 1.0, 1.0])));
        }
    }

    // Apply clicked PDF internal hyperlink jump (with Alt+Left reading-position back stack!).
    if let Some(target_p) = clicked_pdf_link_target {
        let jumped = app.open_docs.get_mut(tab_idx).map(|doc| {
            doc.jump_to_page_with_history(target_p);
            doc.active_page + 1
        });
        if let Some(p_num) = jumped {
            app.notify(crate::i18n::fill(
                "Jumped to Page {p_num} (Alt+← to return)",
                &[&p_num],
            ));
        }
    }

    // Toggle clicked Interactive Smart Paper Field (Checkbox or StudyTimer) (C023)
    if let Some((p_idx, fid)) = clicked_smart_field
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
        && let Some(sf) = doc
            .notebook
            .pages
            .get_mut(p_idx)
            .and_then(|p| p.smart_fields.iter_mut().find(|f| f.id == fid))
    {
        match &mut sf.kind {
            crate::model::document::SmartFieldKind::Checkbox { checked } => *checked = !*checked,
            crate::model::document::SmartFieldKind::StudyTimer { running, .. } => {
                *running = !*running
            }
            _ => {}
        }
        doc.notebook.touch();
        doc.dirty = true;
    }

    // Apply clicked Occlusion Tape reveal toggle
    if let Some((p_idx, strip_id)) = clicked_tape_toggle
        && app.tools.active_tool != ActiveTool::Tape
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
        && let Some(page) = doc.notebook.pages.get_mut(p_idx)
        && let Some(strip) = page.tape_strips.iter_mut().find(|s| s.id == strip_id)
    {
        strip.revealed = !strip.revealed;
        doc.dirty = true;
    }

    // Apply Audio-Synced Ink seek when tapping a synced stroke!
    if let Some((clip_id, offset_ms)) = clicked_audio_stroke {
        if app.audio.playing_clip_id() == Some(clip_id) {
            app.audio.seek_ms(offset_ms);
            app.notify(crate::i18n::fill(
                "Jumped audio to {}s",
                &[&format_args!("{:.1}", offset_ms as f32 / 1000.0)],
            ));
        } else if let Some(asset_name) = app.open_docs[tab_idx]
            .notebook
            .audio_clips
            .iter()
            .find(|c| c.id == clip_id)
            .map(|c| c.asset_name.clone())
            && let Some(bytes) = app.open_docs[tab_idx]
                .assets
                .files
                .get(&asset_name)
                .cloned()
        {
            match app.audio.play_wav_bytes(clip_id, &bytes, offset_ms) {
                Ok(()) => app.notify(crate::i18n::fill(
                    "Playing synced audio at {}s",
                    &[&format_args!("{:.1}", offset_ms as f32 / 1000.0)],
                )),
                Err(e) => app.notify(e),
            }
        }
    }

    // Prune laser points older than configured fade duration
    let now = Instant::now();
    let max_fade = app.tools.laser_fade_secs.clamp(0.4, 6.0);
    app.laser_trail
        .retain(|pt| now.duration_since(pt.time).as_secs_f32() < max_fade);
    if !app.laser_trail.is_empty() {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    // Render inline editors for active TextBox or StickyNote + Lasso Floating Action Menu
    if interactive_primary {
        show_active_textbox_and_sticky_editors(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_lasso_floating_menu(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_shape_handles(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_stroke_control_nodes(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_interactive_smart_ink_overlays(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_textbox_handles(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_sticky_handles(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_image_handles(ctx, app, tab_idx, &page_rects, px_per_mm);
        show_math_inline(ctx, app, tab_idx, &page_rects, px_per_mm);
    }
    vis_stroke_scratch.clear();
    if vis_stroke_scratch.capacity() > 16_384 {
        vis_stroke_scratch.shrink_to(4096);
    }
    VIS_SCRATCH.with(|c| *c.borrow_mut() = vis_stroke_scratch);
    page_rects.clear();
    if page_rects.capacity() > 4096 {
        page_rects.shrink_to(1024);
    }
    PAGE_RECTS_SCRATCH.with(|c| *c.borrow_mut() = page_rects);
}

/// The pages to get ready before they come into view: two in the direction of travel, one behind.
fn pages_ahead(first: usize, last: usize, down: bool) -> [Option<usize>; 3] {
    if down {
        [Some(last + 1), Some(last + 2), first.checked_sub(1)]
    } else {
        [first.checked_sub(1), first.checked_sub(2), Some(last + 1)]
    }
}

#[cfg(test)]
mod virtual_layout_tests {
    #[test]
    fn the_pages_ahead_are_the_ones_the_scroll_moves_towards() {
        assert_eq!(super::pages_ahead(4, 5, true), [Some(6), Some(7), Some(3)]);
        assert_eq!(super::pages_ahead(4, 5, false), [Some(3), Some(2), Some(6)]);
        assert_eq!(super::pages_ahead(0, 0, false), [None, None, Some(1)]);
    }

    use super::*;
    use crate::model::document::{Page, PageLayoutMode, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn virtual_page_layout_matches_naive_rects_and_culls_500_pages() {
        let pages: Vec<Page> = (0..500)
            .map(|_| Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White))
            .collect();
        let mut vlayout = VirtualPageLayout::default();
        let px_per_mm = BASE_PX_PER_MM;
        vlayout.ensure(&pages, 1, 0, PageLayoutMode::default(), px_per_mm);

        let viewport = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let top_margin = 48.0;
        let pan_y = -45_000.0;
        let mut out = Vec::new();
        vlayout.visible_page_rects(viewport, top_margin, 0.0, pan_y, 800.0, &mut out);

        assert!(!out.is_empty());
        assert!(
            out.len() <= 10,
            "expected culled virtualized slice, got {} pages",
            out.len()
        );

        // Verify exact geometry match against naive full-document vertical accumulation.
        let mut expected_y = viewport.top() + top_margin + pan_y;
        for (idx, p) in pages.iter().enumerate() {
            let (w_mm, h_mm) = p.effective_dimensions_mm();
            let w_px = w_mm * px_per_mm;
            let h_px = h_mm * px_per_mm;
            if let Some((_, got_rect)) = out.iter().find(|(i, _)| *i == idx) {
                let expected_x = viewport.center().x - w_px * 0.5;
                assert!((got_rect.left() - expected_x).abs() < 0.01);
                assert!((got_rect.top() - expected_y).abs() < 0.01);
                assert!((got_rect.width() - w_px).abs() < 0.01);
                assert!((got_rect.height() - h_px).abs() < 0.01);
            }
            expected_y += h_px + PAGE_GAP_PX;
        }
    }

    fn book(count: usize) -> Vec<Page> {
        (0..count)
            .map(|_| Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White))
            .collect()
    }

    fn notebook(count: usize) -> crate::model::document::Notebook {
        let mut nb = crate::model::document::Notebook::new(
            "Book",
            None,
            crate::model::document::CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.pages = book(count);
        nb
    }

    #[test]
    fn a_book_opens_with_its_cover_on_the_right() {
        let pages = book(6);
        let mut layout = VirtualPageLayout::default();
        layout.ensure(&pages, 1, 0, PageLayoutMode::CoverPage, 1.0);
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 5000.0));
        let mut out = Vec::new();
        layout.visible_page_rects(view, 0.0, 0.0, 0.0, 0.0, &mut out);
        let order: Vec<usize> = out.iter().map(|p| p.0).collect();
        assert_eq!(order, [0, 1, 2, 3, 4, 5]);
        for (i, r) in &out {
            // Page numbers in a book are odd on the right.
            assert_eq!(r.left() > 500.0, i % 2 == 0, "page {}", i + 1);
        }
        assert_eq!(out[1].1.top(), out[2].1.top());
        assert!(out[0].1.bottom() < out[1].1.top());
        assert_eq!(out[0].1.left(), out[2].1.left(), "the spine stays in place");
        assert_eq!(layout.row_at_top(-out[3].1.top()).0, 3);
    }

    #[test]
    fn pages_turn_by_what_lies_open() {
        use PageLayoutMode::{CoverPage, Single, TwoPage};
        let walk = |m: PageLayoutMode, forward: bool| {
            let mut at = if forward { 0 } else { 6 };
            let mut seen = vec![m.spread(at, 7)];
            while let Some(p) = m.turned(at, 7, forward) {
                at = p;
                seen.push(m.spread(at, 7));
            }
            seen
        };
        for m in [Single, TwoPage, CoverPage] {
            assert_eq!(walk(m, true), m.layout_row_pairs(7));
            let mut back = walk(m, false);
            back.reverse();
            assert_eq!(back, m.layout_row_pairs(7));
        }
        assert_eq!(CoverPage.spread(2, 7), (1, Some(2)));
    }

    #[test]
    fn a_jump_lands_on_the_page_in_every_layout() {
        let mut nb = notebook(9);
        for mode in [
            PageLayoutMode::Single,
            PageLayoutMode::TwoPage,
            PageLayoutMode::CoverPage,
        ] {
            nb.layout_mode = mode;
            let mut doc = crate::ui::state::OpenDocument::new(nb.clone(), Default::default());
            let px = doc.zoom * BASE_PX_PER_MM;
            let mut layout = VirtualPageLayout::default();
            layout.ensure(&doc.notebook.pages, 1, 0, mode, px);
            doc.virtual_layout = layout.clone();
            for page in 0..9 {
                doc.go_to_page(page);
                let (first, past) = layout.row_at_top(doc.pan_y);
                assert_eq!(first, mode.spread(page, 9).0);
                assert!(past.abs() < 0.1, "{mode:?} {page}: {past}");
            }
            doc.go_to_page(0);
            doc.turn_page(true);
            assert_eq!(doc.active_page, mode.turned(0, 9, true).unwrap());
            doc.pan_y -= 200.0;
            doc.turn_page(false);
            assert_eq!(doc.active_page, mode.turned(0, 9, true).unwrap());
            doc.turn_page(false);
            assert_eq!(doc.active_page, 0);
        }
    }

    #[test]
    fn a_page_at_its_edge_can_be_pulled_both_ways() {
        let ctx = egui::Context::default();
        let mut doc = crate::ui::state::OpenDocument::new(notebook(3), Default::default());
        doc.notebook.scroll_direction = ScrollDirection::Horizontal;
        for x in [0.0, 60.0] {
            let b = PanBounds {
                x,
                y_lo: -500.0,
                y_hi: 0.0,
            };
            ctx.data_mut(|d| d.insert_temp(bounds_key(&doc), b));
            for from in [-x, x] {
                for way in [-20.0, 20.0] {
                    (doc.pan_x, doc.pan_y) = (from, 0.0);
                    apply_pan(&ctx, &mut doc, way, -20.0);
                    assert!((doc.pan_x - from) * way > 100.0, "{x} {from} {way}");
                    assert_eq!(doc.pan_y, -20.0);
                }
            }
            // A slow pull that is let go of falls back; a long one turns the page.
            for (pulls, lands) in [(3, 0), (60, 1)] {
                (doc.pan_x, doc.active_page) = (-x, 0);
                for _ in 0..pulls {
                    apply_pan(&ctx, &mut doc, -20.0, 0.0);
                    pull_page(&ctx, &mut doc);
                }
                let mut flip = doc.flip.unwrap();
                assert!(flip.goal.is_none() && flip.forward);
                flip.at.velocity = 0.0;
                doc.flip = Some(flip);
                let_page_go(&ctx, &mut doc);
                assert_eq!(doc.active_page, lands);
                assert_eq!(doc.flip.unwrap().goal, Some(lands as f32));
                doc.flip = None;
            }
        }
    }

    #[test]
    fn a_fixed_view_shows_the_whole_spread_until_the_reader_zooms() {
        let mut nb = notebook(5);
        nb.layout_mode = PageLayoutMode::CoverPage;
        nb.scroll_direction = ScrollDirection::Horizontal;
        let mut doc = crate::ui::state::OpenDocument::new(nb, Default::default());
        doc.active_page = 1;
        for size in [Vec2::new(1400.0, 900.0), Vec2::new(700.0, 900.0)] {
            let view = Rect::from_min_size(Pos2::ZERO, size);
            fit_pages(&mut doc, view, 62.0);
            let px = doc.zoom * BASE_PX_PER_MM;
            let mode = PageLayoutMode::CoverPage;
            let s = Spread::new(&doc.notebook.pages, mode, (1, Some(2)), px).size;
            assert!(s.x <= size.x - 47.0 && s.y <= size.y - 62.0 - 23.0, "{s:?}");
            assert!(s.x > size.x - 50.0 || s.y > size.y - 62.0 - 26.0, "{s:?}");
        }
        doc.zoom = 2.0;
        fit_pages(&mut doc, Rect::EVERYTHING, 62.0);
        assert_eq!((doc.zoom, doc.fit), (2.0, None));
    }
}
