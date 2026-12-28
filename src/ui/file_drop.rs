//! The card for files dragged onto the window: it takes the file, counts it in and ticks it off.

use std::cell::RefCell;

use egui::epaint::{RectShape, TextShape};
use egui::{
    Align2, Color32, Context, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2,
    pos2, vec2,
};

use super::icons::{IconKind, paint_icon};
use super::motion::{self, EASE, EASE_OUT};
use super::surfaces::Elevation;
use super::theme::{
    ACCENT_DANGER, MINT_GREEN, bg_popover, border_subtle, fill_control, is_dark, semibold_family,
    text_primary, text_secondary,
};

const SIZE: Vec2 = vec2(320.0, 232.0);
const DISC: f32 = 38.0;
const RADIUS: u8 = 28;
/// How long "Import complete" stays.
const STAY: f64 = 1.7;
/// How far a chip leans while it is outside the card.
const LEAN: f32 = -0.26;

#[derive(Clone, Default)]
struct Import {
    label: String,
    size: String,
    done: usize,
    total: usize,
    unit: &'static str,
    /// Whether it worked. The card shows it once the ring has caught up.
    result: Option<bool>,
    shown_at: Option<f64>,
}

#[derive(Default)]
struct State {
    import: Option<Import>,
    /// What was last dragged, kept while the card fades.
    names: Vec<String>,
    hint: String,
    /// Where the chip was when the file was let go.
    let_go: Option<(Pos2, f64)>,
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

pub fn started(ctx: &Context, label: String, bytes: Option<u64>) {
    let now = ctx.input(|i| i.time);
    STATE.with_borrow_mut(|s| {
        s.generation += 1;
        let at = pointer(ctx).unwrap_or(ctx.content_rect().center());
        s.let_go = (!s.names.is_empty()).then_some((at, now));
        s.import = Some(Import {
            label,
            size: bytes.map(file_size).unwrap_or_default(),
            ..Import::default()
        });
    });
    ctx.request_repaint();
}

pub fn progress(done: usize, total: usize, unit: &'static str) {
    STATE.with_borrow_mut(|s| {
        if let Some(i) = &mut s.import {
            (i.done, i.total, i.unit) = (done, total, unit);
        }
    });
}

pub fn finished(ctx: &Context, ok: bool) {
    STATE.with_borrow_mut(|s| {
        if let Some(i) = &mut s.import {
            i.result = Some(ok);
        }
    });
    ctx.request_repaint();
}

pub fn file_size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000 => crate::i18n::fill("{bytes} bytes", &[&bytes]),
        1_000..1_000_000 => crate::i18n::fill("{} KB", &[&format_args!("{:.0}", b / 1e3)]),
        1_000_000..1_000_000_000 => crate::i18n::fill("{} MB", &[&format_args!("{:.1}", b / 1e6)]),
        _ => crate::i18n::fill("{} GB", &[&format_args!("{:.1}", b / 1e9)]),
    }
}

/// Windows sends no pointer events while another program drags a file over the window.
fn pointer(ctx: &Context) -> Option<Pos2> {
    super::chrome::cursor_in_window(ctx).or_else(|| ctx.input(|i| i.pointer.latest_pos()))
}

/// Draw the card if files are over the window or an import is running. `names` are the files being
/// dragged and `hint` says what letting go will do.
pub fn show(ctx: &Context, names: &[String], hint: &str) {
    let hovering = !names.is_empty();
    let now = ctx.input(|i| i.time);
    let id = Id::unique("notesys_file_drop");
    STATE.with_borrow_mut(|s| {
        if hovering {
            names.clone_into(&mut s.names);
            hint.clone_into(&mut s.hint);
        }
        if let Some(i) = &s.import
            && i.shown_at.is_some_and(|t| now - t > STAY)
            && !hovering
        {
            // Fade out with the last thing it said.
            let open = motion::tween(ctx, id.with("open"), 0.0, 0.18, EASE_OUT);
            if open <= 0.0 {
                s.import = None;
                s.names.clear();
                return;
            }
            paint(ctx, id, s, false, open, now);
            return;
        }
        let wanted = hovering || s.import.is_some();
        let open = motion::tween(
            ctx,
            id.with("open"),
            f32::from(wanted),
            if wanted { 0.2 } else { 0.14 },
            EASE_OUT,
        );
        if open <= 0.0 {
            s.names.clear();
            return;
        }
        paint(ctx, id, s, hovering, open, now);
    });
    if hovering {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

fn paint(ctx: &Context, id: Id, s: &mut State, hovering: bool, open: f32, now: f64) {
    let reduced = motion::reduced(ctx);
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, id));
    let ink = |c: Color32| c.gamma_multiply(open);
    p.rect_filled(
        screen,
        0,
        Color32::from_black_alpha(20).gamma_multiply(open),
    );

    let rest = Rect::from_center_size(screen.center(), SIZE.min(screen.size() - vec2(24.0, 24.0)));
    let at = pointer(ctx).unwrap_or(rest.right_bottom() + vec2(24.0, 0.0));
    let over = hovering && rest.expand(16.0).contains(at);
    let lift = motion::tween(ctx, id.with("lift"), f32::from(over), 0.18, EASE_OUT);
    let scale = if reduced {
        1.0
    } else {
        (0.96 + 0.04 * open) * (1.0 + 0.025 * lift)
    };
    let card = Rect::from_center_size(rest.center(), rest.size() * scale);

    let fill = mix(bg_popover(), text_primary(), 0.05 * lift);
    p.add(Elevation::Popover.shadow_under(card, RADIUS, open));
    p.rect(
        card,
        RADIUS,
        ink(fill),
        Stroke::new(1.0_f32, ink(border_subtle())),
        egui::StrokeKind::Inside,
    );

    let disc = card.center_top() + vec2(0.0, 80.0 * scale);
    let import = s.import.as_mut().filter(|_| !hovering);
    let working = motion::tween(
        ctx,
        id.with("working"),
        f32::from(import.is_some()),
        0.2,
        EASE,
    );
    let gen_id = id.with(s.generation);

    // Waiting for a file: an arrow that leans toward where it goes.
    let idle = open * (1.0 - 2.0 * working).max(0.0);
    p.circle_filled(
        disc,
        DISC * scale,
        mix(fill_control(), text_primary(), 0.06 * lift).gamma_multiply(open),
    );
    if idle > 0.0 {
        let c = disc - vec2(0.0, 4.0 * lift);
        let line = Stroke::new(2.25_f32, text_primary().gamma_multiply(idle));
        p.line_segment([c + vec2(0.0, 9.0), c - vec2(0.0, 8.5)], line);
        let head = [
            c + vec2(-7.5, -1.5),
            c - vec2(0.0, 9.0),
            c + vec2(7.5, -1.5),
        ];
        p.add(Shape::line(head.to_vec(), line));
        let title = if s.names.len() > 1 {
            crate::i18n::say("Drop your files here")
        } else {
            crate::i18n::say("Drop your file here")
        };
        words(&p, card, title, &s.hint, idle, 0.0);
    }

    if let Some(import) = import {
        ring(
            ctx,
            &p,
            gen_id,
            disc,
            card,
            import,
            open * (2.0 * working - 1.0).max(0.0),
            now,
        );
    }
    chip(ctx, &p, id, s, hovering, over, at, disc, open, now);
}

/// Title and detail under the disc, `drop` points below where they rest.
fn words(p: &Painter, card: Rect, title: &str, detail: &str, seen: f32, drop: f32) {
    let line = |text: &str, font: FontId, color: Color32, y: f32| {
        let mut job =
            egui::text::LayoutJob::simple(text.to_owned(), font, color, card.width() - 48.0);
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 2;
        let g = p.layout_job(job);
        p.galley(pos2(card.center().x, card.top() + y + drop), g, color);
    };
    line(
        title,
        FontId::new(16.0, semibold_family()),
        text_primary().gamma_multiply(seen),
        142.0,
    );
    line(
        detail,
        FontId::proportional(13.0),
        text_secondary().gamma_multiply(seen),
        168.0,
    );
}

#[expect(clippy::too_many_arguments)]
fn ring(
    ctx: &Context,
    p: &Painter,
    id: Id,
    disc: Pos2,
    card: Rect,
    import: &mut Import,
    seen: f32,
    now: f64,
) {
    let known = import.total > 0;
    let real = match import.result {
        Some(true) => 1.0,
        // Before the first count arrives the ring still moves a little: something is happening.
        _ if !known => 0.06,
        _ => (import.done as f32 / import.total as f32).clamp(0.06, 1.0),
    };
    let part = motion::spring_to(ctx, id.with("part"), real, 0.45, 1.0).clamp(0.0, 1.0);
    if import.shown_at.is_none()
        && (import.result == Some(false) || (import.result == Some(true) && part > 0.985))
    {
        import.shown_at = Some(now);
    }
    let over = f32::from(import.shown_at.is_some());
    let done = motion::tween(ctx, id.with("done"), over, 0.22, EASE_OUT);

    let r = DISC - 1.5;
    let busy = seen * (1.0 - done);
    if busy > 0.0 {
        p.circle_stroke(
            disc,
            r,
            Stroke::new(3.0_f32, text_primary().gamma_multiply(0.12 * busy)),
        );
        let steps = (part * 72.0).ceil().max(1.0) as usize;
        let arc = (0..=steps)
            .map(|i| {
                let a = part * i as f32 / steps as f32 * std::f32::consts::TAU;
                disc + Vec2::angled(a - std::f32::consts::FRAC_PI_2) * r
            })
            .collect();
        p.add(Shape::line(
            arc,
            Stroke::new(3.0_f32, text_primary().gamma_multiply(busy)),
        ));
        super::roll::number(
            ctx,
            p,
            id.with("percent"),
            disc,
            Align2::CENTER_CENTER,
            if known || import.result.is_some() {
                (part * 100.0).round() as i64
            } else {
                0
            },
            "",
            &FontId::new(18.0, semibold_family()),
            text_primary().gamma_multiply(busy),
        );
        let detail = if known {
            crate::i18n::fill("{} of {} {}", &[&import.done, &import.total, &import.unit])
        } else {
            import.size.clone()
        };
        words(
            p,
            card,
            &crate::i18n::fill("Importing {}", &[&import.label]),
            &detail,
            seen * (1.0 - 2.0 * done).max(0.0),
            -4.0 * done,
        );
    }
    if done > 0.0 {
        let ok = import.result == Some(true);
        let grow = motion::spring_to(ctx, id.with("grow"), over, 0.35, 0.72);
        let tick = motion::tween(ctx, id.with("tick"), over, 0.34, EASE);
        let (color, title) = if ok {
            (MINT_GREEN, crate::i18n::say("Import complete"))
        } else {
            (
                ACCENT_DANGER,
                crate::i18n::say("This file could not be imported"),
            )
        };
        p.circle_filled(
            disc,
            DISC * (0.8 + 0.2 * grow),
            color.gamma_multiply(done * seen),
        );
        if ok {
            motion::paint_drawn_checkmark(
                p,
                disc,
                27.0,
                tick,
                Color32::BLACK.gamma_multiply(done * seen),
                3.0,
            );
        } else {
            let bar = Stroke::new(3.0_f32, Color32::WHITE.gamma_multiply(done * seen));
            p.line_segment([disc - vec2(0.0, 11.0), disc + vec2(0.0, 3.0)], bar);
            p.circle_filled(disc + vec2(0.0, 10.0), 2.0, bar.color);
        }
        let detail = if import.size.is_empty() {
            import.label.clone()
        } else {
            format!("{} \u{b7} {}", import.label, import.size)
        };
        words(
            p,
            card,
            title,
            &detail,
            seen * (2.0 * done - 1.0).max(0.0),
            4.0 * (1.0 - done),
        );
    }
}

/// The file itself: it leans while it is outside, straightens over the card and is drawn into the
/// disc when it is let go.
#[expect(clippy::too_many_arguments)]
fn chip(
    ctx: &Context,
    p: &Painter,
    id: Id,
    s: &State,
    hovering: bool,
    over: bool,
    at: Pos2,
    disc: Pos2,
    open: f32,
    now: f64,
) {
    let Some(first) = s.names.first() else { return };
    let lean = motion::spring_to(
        ctx,
        id.with("lean"),
        if over || !hovering { 0.0 } else { LEAN },
        0.35,
        0.75,
    );
    let (center, shrink) = match s.let_go {
        _ if hovering => (at + vec2(44.0, 30.0), 0.0),
        Some((from, when)) if !motion::reduced(ctx) => {
            let t = EASE_OUT.at(((now - when) / 0.26) as f32);
            ((from + vec2(44.0, 30.0)).lerp(disc, t), t)
        }
        _ => return,
    };
    if shrink >= 1.0 {
        return;
    }
    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    let seen = open * (1.0 - shrink * shrink);
    let k = 1.0 - 0.55 * shrink;
    let (paper, ink) = if is_dark() {
        (Color32::WHITE, Color32::BLACK)
    } else {
        (Color32::BLACK, Color32::WHITE)
    };
    let label = if s.names.len() > 1 {
        crate::i18n::fill("{} files", &[&s.names.len()])
    } else {
        first.clone()
    };
    let mut job = egui::text::LayoutJob::simple_singleline(
        label,
        FontId::new(14.0 * k, semibold_family()),
        ink.gamma_multiply(seen),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(180.0);
    let text = p.layout_job(job);
    let size = vec2(text.size().x + 52.0 * k, 44.0 * k);
    let turn = egui::emath::Rot2::from_angle(lean);
    let base = |offset: f32, alpha: f32| {
        let mut r = RectShape::filled(
            Rect::from_center_size(center + turn * vec2(offset, offset), size),
            (14.0 * k) as u8,
            paper.gamma_multiply(seen * alpha),
        );
        r.angle = lean;
        r
    };
    p.add(Elevation::Popover.shadow_under(
        Rect::from_center_size(center, size),
        (14.0 * k) as u8,
        seen,
    ));
    if s.names.len() > 1 {
        p.add(base(5.0, 0.35));
    }
    p.add(base(0.0, 1.0));
    let icon = center + turn * vec2(-size.x * 0.5 + 24.0 * k, 0.0);
    if lean.abs() < 0.01 {
        paint_icon(
            p,
            Rect::from_center_size(icon, Vec2::splat(18.0 * k)),
            IconKind::Page,
            ink.gamma_multiply(seen),
        );
    } else {
        // Icons cannot be turned, so the page is drawn by hand while it leans.
        let page = [
            (-5.5, -7.5),
            (2.0, -7.5),
            (5.5, -4.0),
            (5.5, 7.5),
            (-5.5, 7.5),
        ];
        let line = Stroke::new(1.5_f32, ink.gamma_multiply(seen));
        p.add(Shape::closed_line(
            page.map(|(x, y)| icon + turn * vec2(x, y)).to_vec(),
            line,
        ));
    }
    let corner = center + turn * vec2(-size.x * 0.5 + 40.0 * k, -text.size().y * 0.5);
    p.add(TextShape::new(corner, text, ink).with_angle(lean));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_the_way_people_say_them() {
        assert_eq!(file_size(12), "12 bytes");
        assert_eq!(file_size(973_000), "973 KB");
        assert_eq!(file_size(2_400_000), "2.4 MB");
        assert_eq!(file_size(1_500_000_000), "1.5 GB");
    }

    #[test]
    fn the_card_waits_for_the_ring_then_leaves() {
        let ctx = Context::default();
        let frame = |t: f64, names: &[String]| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(t),
                ..Default::default()
            };
            let mut out = ctx.run_pass(raw, |ctx| show(ctx, names, "Opens as a notebook"));
            out.textures_delta.clear();
            !out.shapes.is_empty()
        };
        let names = vec!["brief.pdf".to_owned()];
        frame(0.0, &names);
        assert!(frame(0.3, &names));
        started(&ctx, "brief.pdf".into(), Some(2_400_000));
        progress(1, 4, "pages");
        frame(0.4, &[]);
        finished(&ctx, true);
        let shown = || STATE.with_borrow(|s| s.import.as_ref().and_then(|i| i.shown_at));
        frame(0.42, &[]);
        assert_eq!(shown(), None, "the ring has not reached the end yet");
        let mut t = 0.42;
        while shown().is_none() && t < 4.0 {
            t += 1.0 / 60.0;
            frame(t, &[]);
        }
        assert!(t < 2.0, "{t}");
        for _ in 0..140 {
            t += 1.0 / 60.0;
            frame(t, &[]);
        }
        assert!(STATE.with_borrow(|s| s.import.is_none()));
    }
}
