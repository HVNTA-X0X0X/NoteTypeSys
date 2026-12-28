//! Short messages at the bottom of the window.
//!
//! New ones slide in over the last, which shrink back into a stack; pointing at the stack fans it out
//! and holds every clock. A message is always shown whole and can be swiped away. One that removed
//! something carries Undo, and no newer message covers it.

use egui::{
    Color32, Context, CursorIcon, FontId, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, Vec2,
    pos2, vec2,
};

use super::icons::{IconKind, paint_icon};
use super::motion::{self, EASE_OUT};
use super::surfaces::Elevation;
use super::theme::{
    ACCENT_DANGER, MINT_GREEN, design_palette, semibold_family, text_primary, token_color,
};

/// How many show behind one another; older ones wait underneath.
const VISIBLE: usize = 3;
const MAX: usize = 8;
/// Of one line. A longer message grows.
const HEIGHT: f32 = 44.0;
const ROUND: f32 = HEIGHT * 0.5;
/// Space around the button, which makes its corners follow the capsule's.
const INSET: f32 = 6.0;
const GAP: f32 = 10.0;
/// How much of the ones behind peeks out.
const PEEK: f32 = 9.0;
const ENTER: f32 = 0.32;
const LEAVE: f32 = 0.18;
/// A swipe this long, or this fast (points per second), lets go of the message.
const SWIPE: f32 = 45.0;
const FLICK: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Warning,
    Error,
}

struct Toast<A> {
    id: u64,
    kind: Kind,
    text: String,
    action: Option<(&'static str, A)>,
    /// Seconds it has been in front of the user, not counting time spent under the pointer.
    age: f32,
    /// Seconds since it was told to go.
    leaving: Option<f32>,
    drag: Vec2,
}

impl<A> Toast<A> {
    /// Long enough to read, longer when there is something to decide.
    fn life(&self) -> f32 {
        let least: f32 = match self.kind {
            _ if self.action.is_some() => 8.0,
            Kind::Error => 9.0,
            Kind::Warning => 6.0,
            _ => 4.0,
        };
        // People read about 18 letters in a second.
        least.max(2.0 + self.text.chars().count() as f32 / 18.0)
    }
}

pub struct ToastHost<A> {
    /// Oldest first.
    toasts: Vec<Toast<A>>,
    next: u64,
    /// When the clocks were last moved, in seconds.
    seen: f64,
}

impl<A> Default for ToastHost<A> {
    fn default() -> Self {
        Self {
            toasts: Vec::new(),
            next: 0,
            seen: 0.0,
        }
    }
}

impl<A: Copy> ToastHost<A> {
    pub fn push(&mut self, kind: Kind, text: impl Into<String>, action: Option<(&'static str, A)>) {
        let text = text.into();
        let text = crate::i18n::heard(&text).into_owned();
        // Saying the same thing again only starts its clock over.
        if let Some(last) = self.toasts.last_mut()
            && last.text == text
            && last.leaving.is_none()
        {
            last.age = last.age.min(ENTER);
            last.action = action;
            return;
        }
        self.next += 1;
        self.toasts.push(Toast {
            id: self.next,
            kind,
            text,
            action,
            age: 0.0,
            leaving: None,
            drag: Vec2::ZERO,
        });
        if self.toasts.len() > MAX {
            let keeps = self.held();
            let oldest = (0..self.toasts.len()).find(|i| Some(*i) != keeps);
            self.toasts.remove(oldest.unwrap_or(0));
        }
    }

    /// The newest message that can take something back. It stays in full view.
    fn held(&self) -> Option<usize> {
        self.toasts
            .iter()
            .rposition(|t| t.action.is_some() && t.leaving.is_none())
    }

    /// Lets go of the message whose Undo was used in another way.
    pub fn dismiss_undo(&mut self) {
        if let Some(i) = self.held() {
            self.toasts[i].leaving = Some(0.0);
        }
    }

    /// Move the clocks. `held` stops them, so nothing vanishes while it is being read.
    fn tick(&mut self, dt: f32, held: bool) {
        for t in &mut self.toasts {
            if let Some(gone) = &mut t.leaving {
                *gone += dt.min(0.05);
            } else {
                if t.age < ENTER {
                    // One that has just come is seen coming in, however long the window slept.
                    t.age += dt.min(0.05);
                } else if !held {
                    t.age += dt;
                }
                if t.age > t.life() {
                    t.leaving = Some(0.0);
                }
            }
        }
        self.toasts.retain(|t| t.leaving.is_none_or(|g| g < LEAVE));
    }

    /// Draw the stack with its front message resting on the bottom of `area`. Returns the action the
    /// user chose.
    pub fn show(&mut self, ctx: &Context, area: Rect) -> Option<A> {
        let host = Id::unique("notesys_toasts");
        if self.toasts.is_empty() {
            return None;
        }
        let reduced = motion::reduced(ctx);
        let (now, pointer) = ctx.input(|i| (i.time, i.pointer.latest_pos()));
        let dt = (now - self.seen).max(0.0) as f32;
        self.seen = now;
        let last = ctx.data(|d| d.get_temp::<Rect>(host));
        let fanned = last.is_some_and(|r| pointer.is_some_and(|p| r.expand(6.0).contains(p)))
            && !motion::touch(ctx);
        let dragging = self.toasts.iter().any(|t| t.drag != Vec2::ZERO);
        self.tick(dt, fanned || dragging);
        let fan = motion::spring_to(ctx, host.with("fan"), f32::from(fanned), 0.32, 0.86);

        let mut chosen = None;
        let mut bounds = Rect::NOTHING;
        let width = (area.width() - 32.0).clamp(120.0, 520.0);
        egui::Area::new(host)
            .order(Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(ctx.content_rect());
                // From the front one back: how far each is from being covered, and where it ends.
                // One that is leaving gives its place up at once so the rest can close in.
                let held = self.held();
                let mut front = Rect::NOTHING;
                let mut place = 0;
                let mut rows = Vec::with_capacity(self.toasts.len());
                for (i, t) in self.toasts.iter().enumerate().rev() {
                    let id = host.with(t.id);
                    let button = t.action.map(|(label, _)| {
                        ui.painter().layout_no_wrap(
                            label.to_owned(),
                            FontId::new(13.0, semibold_family()),
                            token_color(design_palette().surface_primary),
                        )
                    });
                    let icon = if t.kind == Kind::Info { 0.0 } else { 26.0 };
                    let tail = button
                        .as_ref()
                        .map_or(18.0, |b| b.size().x + 32.0 + INSET + 14.0);
                    let text = ui
                        .painter()
                        .layout_job(lines(&t.text, width - 18.0 - icon - tail));
                    let size = vec2(
                        18.0 + icon + text.size().x + tail,
                        (text.size().y + 2.0 * 13.0).max(HEIGHT),
                    );
                    let depth = motion::spring_to(ctx, id.with("depth"), place as f32, 0.38, 0.9);
                    // One is open when nothing covers it.
                    let open = if place == 0 || Some(i) == held {
                        1.0
                    } else {
                        fan.clamp(0.0, 1.0)
                    };
                    let open =
                        motion::spring_to(ctx, id.with("open"), open, 0.3, 0.9).clamp(0.0, 1.0);
                    let rest = if front.is_positive() {
                        let covered = front.top() - PEEK + size.y.min(front.height());
                        egui::lerp(covered..=front.top() - GAP, open)
                    } else {
                        area.bottom()
                    };
                    let bottom = motion::spring_to(ctx, id.with("bottom"), rest, 0.38, 0.9);
                    let height = if front.is_positive() {
                        egui::lerp(size.y.min(front.height())..=size.y, open)
                    } else {
                        size.y
                    };
                    let at = pos2(area.center().x, bottom - height * 0.5);
                    let body = Rect::from_center_size(at, vec2(size.x, height));
                    if t.leaving.is_none() {
                        place += 1;
                        front = body;
                        if place <= VISIBLE || open > 0.5 {
                            bounds = bounds.union(body);
                        }
                    }
                    rows.push((body, depth, open, text, button, icon));
                }
                for (t, row) in self.toasts.iter_mut().zip(rows.into_iter().rev()) {
                    let (body, depth, open, text, button, icon) = row;
                    let id = host.with(t.id);
                    // In the stack each one back is a little smaller.
                    let scale = egui::lerp((1.0 - 0.05 * depth).max(0.6)..=1.0, open);
                    let enter = if reduced {
                        1.0
                    } else {
                        EASE_OUT.at(t.age / ENTER)
                    };
                    let gone = t.leaving.map_or(0.0, |g| EASE_OUT.at(g / LEAVE));
                    let slide = if reduced {
                        0.0
                    } else {
                        (1.0 - enter) * 28.0 + gone * 10.0
                    };
                    let deep = egui::lerp((VISIBLE as f32 - depth).clamp(0.0, 1.0)..=1.0, open);
                    let seen =
                        enter * (1.0 - gone) * deep * (1.0 - t.drag.length() / 260.0).max(0.0);
                    if seen <= 0.0 {
                        continue;
                    }
                    let center = body.center() + vec2(0.0, slide) + t.drag;
                    let rect =
                        Rect::from_center_size(center, vec2(body.width() * scale, body.height()));

                    let p = ui.painter();
                    let radius = (rect.height() * 0.5).min(ROUND) as u8;
                    let mut under = p.clone();
                    under.set_opacity(seen);
                    let dark = super::theme::is_dark();
                    super::surfaces::paint(&under, rect, radius.into(), dark, Elevation::Popover);
                    // Words belong to the front one until the stack opens.
                    let said = seen * open;
                    if said <= 0.02 {
                        continue;
                    }
                    let mid = rect.left_center();
                    mark(p, t.kind, mid + vec2(26.0, 0.0), said);
                    let color = text_primary().gamma_multiply(said);
                    p.galley(mid + vec2(18.0 + icon, -text.size().y * 0.5), text, color);
                    if t.leaving.is_some() || open < 0.9 {
                        continue;
                    }
                    let drag = ui.interact(rect, id.with("body"), Sense::drag());
                    drag.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Label, true, t.text.as_str())
                    });
                    if let (Some(b), Some((_, action))) = (button, t.action) {
                        let r = Rect::from_min_max(
                            pos2(
                                rect.right() - INSET - b.size().x - 32.0,
                                rect.center().y - ROUND + INSET,
                            ),
                            pos2(rect.right() - INSET, rect.center().y + ROUND - INSET),
                        );
                        let press = ui
                            .interact(r, id.with("action"), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        press.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, b.text())
                        });
                        let k = motion::press_scale(
                            ctx,
                            id.with("press"),
                            press.is_pointer_button_down_on(),
                            press.hovered(),
                        );
                        let shown = Rect::from_center_size(r.center(), r.size() * k);
                        p.rect_filled(shown, (shown.height() * 0.5) as u8, color);
                        p.galley(r.center() - b.size() * 0.5, b, Color32::PLACEHOLDER);
                        if press.clicked() {
                            chosen = Some(action);
                            t.leaving = Some(0.0);
                        }
                    }
                    if drag.dragged() {
                        // Free sideways and down; up gives way slowly.
                        t.drag += drag.drag_delta();
                        t.drag.y = t.drag.y.max(-10.0);
                    } else if t.drag != Vec2::ZERO {
                        let speed = ui.input(|i| i.pointer.velocity());
                        if drag.drag_stopped()
                            && (t.drag.x.abs() > SWIPE
                                || t.drag.y > SWIPE
                                || speed.x.abs() > FLICK
                                || speed.y > FLICK)
                        {
                            t.leaving = Some(0.0);
                        } else {
                            t.drag *= 0.8_f32.powf(dt * 60.0);
                            if t.drag.length() < 0.5 {
                                t.drag = Vec2::ZERO;
                            }
                        }
                    }
                }
            });
        ctx.data_mut(|d| d.insert_temp(host, bounds));
        ctx.move_to_top(LayerId::new(Order::Foreground, host));

        let moving = self
            .toasts
            .iter()
            .any(|t| t.age < ENTER || t.leaving.is_some() || t.drag != Vec2::ZERO);
        if moving {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        } else if !fanned {
            let next = self
                .toasts
                .iter()
                .map(|t| t.life() - t.age)
                .fold(f32::MAX, f32::min);
            crate::perf::request_repaint_after(std::time::Duration::from_secs_f32(
                next.clamp(0.01, 30.0),
            ));
        }
        chosen
    }
}

fn lines(text: &str, width: f32) -> egui::text::LayoutJob {
    let font = FontId::proportional(14.0);
    egui::text::LayoutJob::simple(text.to_owned(), font, Color32::PLACEHOLDER, width)
}

fn mark(p: &egui::Painter, kind: Kind, at: Pos2, seen: f32) {
    let (color, ink) = match kind {
        Kind::Info => return,
        Kind::Success => (MINT_GREEN, Color32::BLACK),
        Kind::Warning => (token_color(design_palette().warning), Color32::BLACK),
        Kind::Error => (ACCENT_DANGER, Color32::WHITE),
    };
    p.circle_filled(at, 9.0, color.gamma_multiply(seen));
    let ink = ink.gamma_multiply(seen);
    if kind == Kind::Success {
        paint_icon(
            p,
            Rect::from_center_size(at, Vec2::splat(11.0)),
            IconKind::Check,
            ink,
        );
    } else {
        p.line_segment(
            [at - vec2(0.0, 4.0), at + vec2(0.0, 1.0)],
            Stroke::new(1.75_f32, ink),
        );
        p.circle_filled(at + vec2(0.0, 4.0), 1.1, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeating_a_message_does_not_stack_it() {
        let mut h = ToastHost::<u8>::default();
        h.push(Kind::Info, "Saved", None);
        h.tick(2.0, false);
        h.push(Kind::Info, "Saved", None);
        assert_eq!(h.toasts.len(), 1);
        assert!(h.toasts[0].age <= ENTER);
        h.push(Kind::Info, "Copied", None);
        assert_eq!(h.toasts.len(), 2);
    }

    #[test]
    fn holding_stops_the_clock_and_undo_stays_longer() {
        let mut h = ToastHost::default();
        h.push(Kind::Info, "Deleted", Some(("Undo", 1u8)));
        h.push(Kind::Info, "Saved", None);
        h.tick(1.0, false);
        for _ in 0..100 {
            h.tick(1.0, true);
        }
        assert_eq!(h.toasts.len(), 2);
        h.tick(4.0, false);
        for _ in 0..4 {
            h.tick(LEAVE, false);
        }
        assert_eq!(h.toasts.len(), 1);
        assert_eq!(h.toasts[0].text, "Deleted");
    }

    #[test]
    fn a_message_goes_on_time_in_a_window_at_rest() {
        let ctx = Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0));
        let mut h = ToastHost::<u8>::default();
        let at = |h: &mut ToastHost<u8>, time: f64| {
            let raw = egui::RawInput {
                screen_rect: Some(area),
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_pass(raw, |ctx| {
                h.show(ctx, area);
            });
            out.textures_delta.clear();
            h.toasts.len()
        };
        at(&mut h, 100.0);
        h.push(Kind::Info, "Saved", None);
        assert_eq!(
            at(&mut h, 200.0),
            1,
            "a long sleep before it does not count"
        );
        for i in 1..10 {
            at(&mut h, 200.0 + f64::from(i) * 0.05);
        }
        assert_eq!(at(&mut h, 203.0), 1);
        // No frame in between: nothing else was going on.
        at(&mut h, 205.0);
        for i in 1..6 {
            at(&mut h, 205.0 + f64::from(i) * 0.05);
        }
        assert_eq!(at(&mut h, 205.4), 0);
    }

    #[test]
    fn never_grows_without_end() {
        let mut h = ToastHost::<u8>::default();
        for i in 0..40 {
            h.push(Kind::Error, i.to_string(), None);
        }
        assert_eq!(h.toasts.len(), MAX);
        assert_eq!(h.toasts.last().unwrap().text, "39");
    }

    #[test]
    fn a_message_with_undo_outlives_the_crowd() {
        let mut h = ToastHost::default();
        h.push(Kind::Info, "Deleted", Some(("Undo", 1u8)));
        for i in 0..40 {
            h.push(Kind::Error, i.to_string(), None);
        }
        assert_eq!(h.toasts.len(), MAX);
        assert_eq!(h.held(), Some(0));
        assert_eq!(h.toasts[0].text, "Deleted");
    }

    #[test]
    fn long_messages_get_longer_and_taller() {
        let mut h = ToastHost::<u8>::default();
        h.push(Kind::Info, "word ".repeat(60), None);
        assert!(h.toasts[0].life() > 15.0);
        let ctx = Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0));
        let raw = egui::RawInput {
            screen_rect: Some(area),
            ..Default::default()
        };
        let mut out = ctx.run_pass(raw, |ctx| {
            h.show(ctx, area);
        });
        out.textures_delta.clear();
        let all = ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("notesys_toasts")))
            .unwrap();
        assert!(all.height() > 2.0 * HEIGHT && all.width() <= 520.0 && all.bottom() <= 600.0);
    }

    #[test]
    fn draws_every_stage_and_returns_the_action() {
        let ctx = Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0));
        let mut h = ToastHost::default();
        for (i, k) in [Kind::Info, Kind::Success, Kind::Warning, Kind::Error]
            .into_iter()
            .enumerate()
        {
            h.push(k, format!("Message {i}"), Some(("Undo", i)));
        }
        let mut events = Vec::new();
        let mut got = None;
        for f in 0..60 {
            if f == 50 {
                // The button of the front message: right end of the capsule.
                let b = ctx
                    .data(|d| d.get_temp::<Rect>(Id::unique("notesys_toasts")))
                    .unwrap();
                let at = pos2(b.right() - 30.0, b.bottom() - 22.0);
                events = vec![egui::Event::PointerMoved(at)];
            }
            if f == 52 || f == 54 {
                let b = ctx
                    .data(|d| d.get_temp::<Rect>(Id::unique("notesys_toasts")))
                    .unwrap();
                events = vec![egui::Event::PointerButton {
                    pos: pos2(b.right() - 30.0, b.bottom() - 22.0),
                    button: egui::PointerButton::Primary,
                    pressed: f == 52,
                    modifiers: egui::Modifiers::NONE,
                }];
            }
            let raw = egui::RawInput {
                screen_rect: Some(area),
                time: Some(f as f64 / 60.0),
                events: std::mem::take(&mut events),
                ..Default::default()
            };
            let mut out = ctx.run_pass(raw, |ctx| got = got.or(h.show(ctx, area)));
            out.textures_delta.clear();
        }
        assert_eq!(got, Some(3));
    }
}
