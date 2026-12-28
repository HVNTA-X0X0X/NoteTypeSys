//! Icons that move: play turns into pause, an arrow turns to where the list goes, a bell rings when
//! it is clicked. The shapes come from `notesys_design_system::morph`, after morphicons (MIT).

use std::cell::RefCell;
use std::rc::Rc;

use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::{Color32, Context, Id, Pos2, Rect, Shape, Ui, Vec2, vec2};
use notesys_design_system::morph::{self, Line, Moving, Plan, Spring, Step};
use resvg::{tiny_skia::PathSegment, usvg};
use rustc_hash::FxHashMap;

use super::svg_icons;
use crate::perf::{RepaintTier, request_repaint_tier};

/// Icons that stand for states of one thing. A place where any other icon turns up shows another
/// thing, and there nothing should move.
const STATES: &[&[&str]] = &[
    &["play", "pause", "stop"],
    &["mic", "stop"],
    &["star", "star-filled"],
    &["bookmark", "bookmark-filled"],
    &[
        "chevron-up",
        "chevron-down",
        "chevron-left",
        "chevron-right",
    ],
    &["copy", "check"],
    &["sun", "moon"],
    &["cloud", "cloud-off"],
    &["eye", "read-only"],
    &["lock", "lock-open"],
    &["plus", "close", "minus", "check"],
    &["grid", "list"],
    &["lasso", "shapes"],
];

fn same_thing(a: &str, b: &str) -> bool {
    STATES.iter().any(|s| s.contains(&a) && s.contains(&b))
}

/// How an icon answers a click: turned clockwise by an angle and moved by a share of its size,
/// `t` seconds after it.
fn answer(slug: &str, t: f32) -> (f32, Vec2) {
    // There and back once, softly. And back and forth, fading.
    let once = (t / TAP * std::f32::consts::PI).sin().max(0.0) * (1.0 - t / TAP);
    let ring = (t * 32.0).sin() * (1.0 - t / TAP).powi(2);
    let turn = |degrees: f32, share: f32| (degrees.to_radians() * share, Vec2::ZERO);
    let go = |x: f32, y: f32| (0.0, vec2(x, y) * once);
    match slug {
        // These look the same after the turn.
        "gear" | "sun" => turn(45.0, super::widgets::spring_curve(t, 0.26, 0.8) - 1.0),
        "plus" | "close" => turn(90.0, super::widgets::spring_curve(t, 0.24, 0.8) - 1.0),
        "undo" => turn(-34.0, once),
        "redo" | "rotate" => turn(34.0, once),
        "bell" => turn(16.0, ring),
        "trash" => turn(8.0, ring),
        "sparkles" | "sparkle-wand" => turn(12.0, ring),
        "export" | "share" => go(0.0, -0.16),
        "import" => go(0.0, 0.16),
        "chevron-left" => go(-0.2, 0.0),
        "chevron-right" => go(0.2, 0.0),
        "swap" => turn(180.0, super::widgets::spring_curve(t, 0.26, 0.85) - 1.0),
        _ => (0.0, Vec2::ZERO),
    }
}

/// How long the answer takes.
const TAP: f32 = 0.5;

struct Icon {
    slug: &'static str,
    seen: u64,
    flight: Option<Flight>,
}

struct Flight {
    from: &'static str,
    /// None when the two cannot be laid on each other. Then one fades into the other.
    plan: Option<Rc<Plan>>,
    spring: Spring,
}

type Pair = (&'static str, &'static str);

#[derive(Default)]
struct Shown {
    icons: FxHashMap<Id, Icon>,
    taps: FxHashMap<Id, (&'static str, f64)>,
    plans: FxHashMap<Pair, Option<Rc<Plan>>>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
}

/// Says that the icon of `id` was clicked.
pub fn tap(ctx: &Context, id: Id, slug: &'static str) {
    if !super::motion::reduced(ctx) && answer(slug, TAP * 0.3) != (0.0, Vec2::ZERO) {
        let now = ctx.input(|i| i.time);
        SHOWN.with_borrow_mut(|s| s.taps.insert(id, (slug, now)));
    }
}

/// Like `paint_icon`, for a place that shows states of one thing: when `slug` becomes another, the
/// one turns into the other.
pub fn paint(ui: &Ui, id: Id, rect: Rect, slug: &'static str, color: Color32) {
    paint_weighted(ui, id, rect, slug, color, 100);
}

pub fn paint_weighted(
    ui: &Ui,
    id: Id,
    rect: Rect,
    slug: &'static str,
    color: Color32,
    weight: u16,
) {
    let ctx = ui.ctx();
    let still = SHOWN.with_borrow_mut(|shown| {
        let frame = ctx.cumulative_frame_nr();
        if shown.icons.len() > 600 {
            shown.icons.retain(|_, icon| icon.seen + 2 > frame);
        }
        let icon = shown.icons.entry(id).or_insert(Icon {
            slug,
            seen: frame,
            flight: None,
        });
        if icon.slug != slug {
            let from = std::mem::replace(&mut icon.slug, slug);
            let moves =
                icon.seen + 2 > frame && same_thing(from, slug) && !super::motion::reduced(ctx);
            icon.flight = moves.then(|| {
                // On its way already, it goes on from what is seen and keeps its speed.
                let plan = match icon.flight.take() {
                    Some(Flight {
                        plan: Some(plan),
                        mut spring,
                        ..
                    }) => {
                        let seen = plan.shape(spring.at);
                        spring.restart();
                        let next = lines(slug).map(|to| Rc::new(Plan::new(&seen, &to)));
                        (next, spring)
                    }
                    _ => {
                        let known = shown.plans.entry((from, slug));
                        let made = || Some(Rc::new(Plan::new(&lines(from)?, &lines(slug)?)));
                        (known.or_insert_with(made).clone(), Spring::default())
                    }
                };
                Flight {
                    from,
                    plan: plan.0,
                    spring: plan.1,
                }
            });
        }
        icon.seen = frame;
        let flight = icon.flight.as_mut()?;
        if !flight.spring.step(ctx.input(|i| i.stable_dt)) {
            icon.flight = None;
            return None;
        }
        request_repaint_tier(RepaintTier::Continuous);
        let t = flight.spring.at;
        let Some(plan) = &flight.plan else {
            return Some(Err((flight.from, t.clamp(0.0, 1.0))));
        };
        Some(Ok(plan.at(t).collect::<Vec<Moving>>()))
    });
    let painter = ui.painter();
    match still {
        Some(Ok(moving)) => {
            let scale = rect.width().min(rect.height()) / 24.0;
            let corner = rect.center() - Vec2::splat(12.0 * scale);
            let thin = 1.0 / ctx.pixels_per_point();
            for line in &moving {
                let width = (line.width * scale * f32::from(weight) / 100.0).max(thin);
                painter.add(drawn(line, corner, scale, width, color));
            }
        }
        Some(Err((from, t))) => {
            let sized = |s: f32| Rect::from_center_size(rect.center(), rect.size() * s);
            let old = color.gamma_multiply(1.0 - t);
            svg_icons::paint(painter, sized(1.0 - 0.2 * t), from, old);
            svg_icons::paint(painter, sized(0.8 + 0.2 * t), slug, color.gamma_multiply(t));
        }
        None => {
            let (angle, shift) = answering(ctx, id, slug);
            let rect = rect.translate(shift * rect.width());
            svg_icons::paint_turned(painter, rect, slug, color, weight, angle);
        }
    }
}

fn answering(ctx: &Context, id: Id, slug: &'static str) -> (f32, Vec2) {
    SHOWN.with_borrow_mut(|shown| {
        if shown.taps.is_empty() {
            return (0.0, Vec2::ZERO);
        }
        let now = ctx.input(|i| i.time);
        shown.taps.retain(|_, (_, at)| now - *at < f64::from(TAP));
        match shown.taps.get(&id) {
            Some((tapped, at)) if *tapped == slug => {
                request_repaint_tier(RepaintTier::Continuous);
                answer(slug, (now - at) as f32)
            }
            _ => (0.0, Vec2::ZERO),
        }
    })
}

/// The lines of an icon, or None when it is more than lines and one filled part.
fn lines(slug: &str) -> Option<Vec<Line>> {
    fn collect(group: &usvg::Group, out: &mut Vec<Line>) {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => collect(group, out),
                usvg::Node::Path(path) => {
                    let at = path.abs_transform();
                    let point = |p: resvg::tiny_skia::Point| {
                        [
                            at.sx * p.x + at.kx * p.y + at.tx,
                            at.ky * p.x + at.sy * p.y + at.ty,
                        ]
                    };
                    let mut last = [0.0; 2];
                    let steps = path.data().segments().map(|s| match s {
                        PathSegment::MoveTo(p) => {
                            last = point(p);
                            Step::Move(last)
                        }
                        PathSegment::LineTo(p) => {
                            last = point(p);
                            Step::Line(last)
                        }
                        PathSegment::QuadTo(c, p) => {
                            let (c, p) = (point(c), point(p));
                            let third = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
                            let a = [third(last[0], c[0]), third(last[1], c[1])];
                            let b = [third(p[0], c[0]), third(p[1], c[1])];
                            last = p;
                            Step::Curve(a, b, p)
                        }
                        PathSegment::CubicTo(a, b, p) => {
                            last = point(p);
                            Step::Curve(point(a), point(b), last)
                        }
                        PathSegment::Close => Step::Close,
                    });
                    let width = path.stroke().map_or(0.0, |s| s.width().get() * at.sx.abs());
                    out.extend(morph::lines(steps, width, path.fill().is_some()));
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    collect(
        svg_icons::tree(svg_icons::icon_svg(slug)?)?.root(),
        &mut out,
    );
    let filled = out.iter().filter(|l| l.filled).count();
    (!out.is_empty() && filled <= 1).then_some(out)
}

fn drawn(line: &Moving, corner: Pos2, scale: f32, width: f32, color: Color32) -> Shape {
    let at = |p: &[f32; 2]| corner + vec2(p[0], p[1]) * scale;
    let mut shapes = Vec::with_capacity(3);
    if line.fill > 0.0 {
        // Around the middle, which every star and ribbon can be filled from.
        let color = color.gamma_multiply(line.fill);
        let corner = |pos| Vertex {
            pos,
            uv: WHITE_UV,
            color,
        };
        let n = line.points.len() as u32;
        let sum = line
            .points
            .iter()
            .fold(Vec2::ZERO, |s, p| s + at(p).to_vec2());
        let mut fan = Mesh::default();
        fan.vertices.push(corner((sum / n as f32).to_pos2()));
        fan.vertices
            .extend(line.points.iter().map(|p| corner(at(p))));
        fan.indices
            .extend((0..n).flat_map(|i| [0, 1 + i, 1 + (i + 1) % n]));
        shapes.push(Shape::mesh(fan));
    }
    let mut points: Vec<Pos2> = line.points.iter().map(at).collect();
    points.dedup_by(|a, b| a.distance_sq(*b) < 1e-3);
    let (first, last) = (points[0], points[points.len() - 1]);
    let stroke = PathStroke::new(width, color);
    if points.len() < 2 {
        shapes.push(Shape::circle_filled(first, width * 0.5, color));
    } else if line.closed {
        shapes.push(PathShape::closed_line(points, stroke).into());
    } else {
        shapes.push(PathShape::line(points, stroke).into());
        for end in [first, last] {
            shapes.push(Shape::circle_filled(end, width * 0.5, color));
        }
    }
    Shape::Vec(shapes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn every_state_can_turn_into_the_others() {
        for states in STATES {
            for slug in *states {
                let lines = lines(slug).unwrap_or_else(|| panic!("{slug} has no lines"));
                for p in lines.iter().flat_map(|l| l.points) {
                    assert!(p.iter().all(|v| (0.0..=24.0).contains(v)), "{slug}: {p:?}");
                }
            }
        }
        assert!(same_thing("play", "pause") && !same_thing("play", "star"));
    }

    fn show(ctx: &Context, slug: &'static str, time: f64) -> usize {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(24.0));
            paint(ui, Id::unique("live"), rect, slug, Color32::WHITE);
        });
        let mut meshes = 0;
        for shape in &out.shapes {
            meshes += usize::from(matches!(shape.shape, Shape::Vec(_)));
        }
        std::mem::forget(out.textures_delta);
        meshes
    }

    #[test]
    fn a_state_moves_and_another_thing_does_not() {
        let ctx = Context::default();
        assert_eq!(show(&ctx, "play", 0.0), 0);
        assert!(show(&ctx, "pause", 0.02) > 0, "it did not move");
        // Changed back on the way.
        assert!(show(&ctx, "play", 0.06) > 0);
        let rested = (1..90)
            .map(|i| show(&ctx, "play", 0.06 + f64::from(i) / 60.0))
            .fold(None, |_, drawn| Some(drawn));
        assert_eq!(rested, Some(0), "it never came to rest");
        assert_eq!(show(&ctx, "folder", 2.0), 0);
    }

    #[test]
    fn a_tap_ends_where_it_began() {
        for slug in ["undo", "bell", "export", "chevron-left"] {
            let (angle, shift) = answer(slug, TAP);
            assert!(angle.abs() < 1e-3 && shift.length() < 1e-3, "{slug}");
        }
        for slug in ["gear", "plus", "swap"] {
            assert!(answer(slug, TAP).0.abs() < 0.03, "{slug}");
        }
    }
}
